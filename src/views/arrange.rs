use crate::model::{Clip, SongSection, Track, TrackKind};
use crate::phosphor::regular as icons;
use crate::theme::{
    self, ACCENT_AMBER, ACCENT_BLUE, ACCENT_BLUE_BORDER, ACCENT_BLUE_SOFT, ACCENT_CYAN,
    ACCENT_PURPLE, BORDER_STRONG, BORDER_SUBTLE, PLAYHEAD_RED, SURFACE_MUTED, SURFACE_SUBTLE,
    SURFACE_WHITE, TEXT_FAINT, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};
use crate::ui::{AudioView, BottomTab, DawUi, TimelineTool, UiAction, WorkspaceTab};
use crate::widgets;
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, Margin, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2,
};
use uuid::Uuid;

#[derive(Clone, Copy)]
enum TrackMenuTarget {
    Background { bar_start: Option<f64> },
    Header(Uuid),
    Lane { track: Uuid, bar_start: f64 },
    Clip { track: Uuid, clip: Uuid },
}

#[derive(Clone, Debug)]
enum TimelineDragKind {
    ClipMove {
        clip_id: Uuid,
        track_id: Uuid,
        grab_offset_beats: f64,
    },
    ClipResizeRight {
        clip_id: Uuid,
        anchor_start: f64,
    },
    ClipResizeLeft {
        clip_id: Uuid,
        anchor_end: f64,
    },
    SectionMove {
        sec_id: Uuid,
        grab_offset_beats: f64,
    },
    SectionResizeRight {
        sec_id: Uuid,
        anchor_start: f64,
    },
    SectionResizeLeft {
        sec_id: Uuid,
        anchor_end: f64,
    },
    HarmonyMove {
        ev_id: Uuid,
        grab_offset_beats: f64,
    },
    HarmonyResizeRight {
        ev_id: Uuid,
        anchor_start: f64,
    },
    HarmonyResizeLeft {
        ev_id: Uuid,
        anchor_end: f64,
    },
    TempoPointDrag {
        point_id: Uuid,
    },
    AutomationPointDrag {
        track_id: Uuid,
        lane_id: Uuid,
        point_id: Uuid,
        y_top: f32,
        y_bot: f32,
    },
}

const AUTO_LANE_H: f32 = 52.0;

#[derive(Clone, Copy, Debug)]
struct TrackResizeDrag {
    track_id: Uuid,
    start_h: f32,
    start_y: f32,
}

pub fn show(
    ui_state: &mut DawUi,
    ui: &mut egui::Ui,
    audio: &AudioView,
    actions: &mut Vec<UiAction>,
) {
    let bpb = ui_state.project.beats_per_bar().max(0.25);
    let mut ppb = ui_state.pixels_per_beat.clamp(12.0, 160.0);
    let project_end = ui_state.project.duration_beats().max(bpb * 8.0);
    let total_bars = ((project_end / bpb).ceil() as usize + 4).max(12);
    let playhead_beat = audio.position_beats.max(0.0);
    let is_ideas = ui_state.workspace == WorkspaceTab::Ideas;

    theme::main_card_frame()
        .inner_margin(Margin::ZERO)
        .show(ui, |ui| {
            egui::Frame::NONE
                .fill(SURFACE_SUBTLE)
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                .corner_radius(CornerRadius { nw: 12, ne: 12, sw: 0, se: 0 })
                .inner_margin(Margin::symmetric(10, 5))
                .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;

                    // Pointer / Pencil segmented switcher
                    egui::Frame::NONE
                        .fill(SURFACE_WHITE)
                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                        .corner_radius(CornerRadius::same(7))
                        .inner_margin(Margin::same(2))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                if tool_segment(
                                    ui,
                                    icons::CURSOR,
                                    is_ideas || ui_state.timeline_tool == TimelineTool::Pointer,
                                    if is_ideas { "Select or move ideas" } else { "Select / Move / Double-click to create MIDI clip" },
                                )
                                .clicked()
                                {
                                    ui_state.timeline_tool = TimelineTool::Pointer;
                                }
                                if !is_ideas && tool_segment(
                                    ui,
                                    icons::PENCIL_SIMPLE,
                                    ui_state.timeline_tool == TimelineTool::Pencil,
                                    "Pencil tool (Click to create 1-bar MIDI clip)",
                                )
                                .clicked()
                                {
                                    ui_state.timeline_tool = TimelineTool::Pencil;
                                }
                            });
                        });

                    super::hairline_sep(ui);

                    if toolbar_pill(ui, &format!("{} Harmony", icons::MUSIC_NOTES), ui_state.bottom_tab == BottomTab::Harmony && ui_state.show_bottom_dock).clicked() {
                        ui_state.open_harmony();
                    }
                    if toolbar_pill(ui, "Chord map", ui_state.chord_map.open).clicked() {
                        ui_state.chord_map.open = true;
                    }
                    if toolbar_pill(
                        ui,
                        &format!("{} Tempo", icons::LINE_SEGMENTS),
                        ui_state.show_tempo_lane,
                    )
                    .on_hover_text("Show or hide tempo automation lane")
                    .clicked()
                    {
                        ui_state.show_tempo_lane = !ui_state.show_tempo_lane;
                    }

                    let import_resp = toolbar_pill(ui, &format!("{} Import", icons::FOLDER_OPEN), false);
                    let import_id = ui.make_persistent_id("arr_import_menu");
                    egui::Popup::menu(&import_resp).id(import_id).show(|ui| {
                        if ui.button("Import Audio (WAV / MP3)...").clicked() {
                            actions.push(UiAction::ImportAudio);
                            ui.close();
                        }
                        if ui.button("Import MIDI (.mid)...").clicked() {
                            actions.push(UiAction::ImportMidi);
                            ui.close();
                        }
                    });

                    if !is_ideas && toolbar_pill(ui, "+ MIDI", false)
                        .on_hover_text("Add new MIDI track")
                        .clicked()
                    {
                        ui_state.checkpoint();
                        let id = ui_state.project.add_track(TrackKind::Midi);
                        ui_state.select_track(id);
                        ui_state.project_changed();
                        actions.push(UiAction::ProjectChanged);
                    }
                    if !is_ideas && toolbar_pill(ui, "+ Audio", false)
                        .on_hover_text("Add new Audio track")
                        .clicked()
                    {
                        ui_state.checkpoint();
                        let id = ui_state.project.add_track(TrackKind::Audio);
                        ui_state.select_track(id);
                        ui_state.project_changed();
                        actions.push(UiAction::ProjectChanged);
                    }
                    if toolbar_pill(ui, "+ Idea", false)
                        .on_hover_text("Add new Idea scratchpad track")
                        .clicked()
                    {
                        add_idea_track(ui_state, actions);
                    }
                    let has_ideas = ui_state
                        .project
                        .tracks
                        .iter()
                        .any(|t| t.kind == TrackKind::Idea);
                    if (is_ideas || has_ideas)
                        && toolbar_pill(ui, "Fuse Ideas", false)
                            .on_hover_text("Analyze & fuse layered Idea tracks into harmony, bass, and melody")
                            .clicked()
                    {
                        actions.push(UiAction::AnalyzeIdeaStack);
                    }
                    if toolbar_pill(ui, "+ Section", false)
                        .on_hover_text("Add a 4-bar song section")
                        .clicked()
                    {
                        add_new_section(ui_state, bpb * 4.0, None, actions);
                    }

                    // Right cluster: Zoom & Snap
                    ui.allocate_ui_with_layout(
                        Vec2::new(ui.available_size_before_wrap().x.max(154.0), 26.0),
                        egui::Layout::right_to_left(Align::Center),
                        |ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        let snap_lbl = format!("{} {}", icons::MAGNET, snap_name(ui_state.snap_beats));
                        if toolbar_pill(ui, &snap_lbl, ui_state.snap_enabled)
                            .on_hover_text("Toggle timeline grid snap")
                            .clicked()
                        {
                            ui_state.snap_enabled = !ui_state.snap_enabled;
                        }
                        if toolbar_pill(ui, "+", false).on_hover_text("Zoom in").clicked() {
                            ppb = (ui_state.pixels_per_beat * 1.2).clamp(12.0, 160.0);
                            ui_state.pixels_per_beat = ppb;
                        }
                        ui.label(theme::text_mono(
                            format!("{:.0}px", ppb),
                            10.5,
                            TEXT_MUTED,
                        ));
                        if toolbar_pill(ui, "−", false).on_hover_text("Zoom out").clicked() {
                            ppb = (ui_state.pixels_per_beat / 1.2).clamp(12.0, 160.0);
                            ui_state.pixels_per_beat = ppb;
                        }
                    });
                });
            });

            ui.spacing_mut().item_spacing = Vec2::ZERO;

            // ── 2. Pinned Top (Ruler / Sections / Harmony) + Scrollable Tracks + Bottom Scrollbar ──
            let visible_tracks: Vec<(usize, Track)> = ui_state
                .project
                .tracks
                .iter()
                .enumerate()
                .filter(|(_, t)| {
                    if is_ideas {
                        t.kind == TrackKind::Idea || t.idea_preview_owner.is_some()
                    } else {
                        t.kind != TrackKind::Idea
                    }
                })
                .map(|(i, t)| (i, t.clone()))
                .collect();

            let header_w = 212.0_f32;
            let ruler_h = 22.0_f32;
            let sec_h = 23.0_f32;
            let harm_h = 26.0_f32;
            let tempo_h = if ui_state.show_tempo_lane { 34.0_f32 } else { 0.0_f32 };
            let default_track_h = 46.0_f32;
            let min_track_h = 44.0_f32;
            let max_track_h = 220.0_f32;
            let scrollbar_h = 10.0_f32;

            let heights_store_id = egui::Id::new("arrange_track_heights");
            let mut track_heights: std::collections::HashMap<Uuid, f32> = ui
                .data(|d| d.get_temp(heights_store_id))
                .unwrap_or_default();

            let total_tracks_h: f32 = if visible_tracks.is_empty() {
                default_track_h
            } else {
                visible_tracks
                    .iter()
                    .map(|(_, t)| {
                        let clip_h = track_heights
                            .get(&t.id)
                            .copied()
                            .unwrap_or(default_track_h)
                            .clamp(min_track_h, max_track_h);
                        let auto_h = if t.automation.iter().any(|l| l.visible) {
                            AUTO_LANE_H
                        } else {
                            0.0
                        };
                        clip_h + auto_h
                    })
                    .sum()
            };

            let remain_h =
                ui.available_height().max(ruler_h + sec_h + harm_h + tempo_h + min_track_h + scrollbar_h);
            let tracks_view_h =
                (remain_h - ruler_h - sec_h - harm_h - tempo_h - scrollbar_h).max(min_track_h);
            let max_vscroll = (total_tracks_h - tracks_view_h).max(0.0);

            let vscroll_store_id = ui.make_persistent_id("arrange_tracks_vscroll_y");
            let mut vscroll_y = ui
                .data(|d| d.get_temp::<f32>(vscroll_store_id).unwrap_or(0.0))
                .clamp(0.0, max_vscroll);

            let grid_w = ui.available_width();
            let vscroll_w = if max_vscroll > 0.0 { 9.0_f32 } else { 0.0_f32 };
            let grid_h = ruler_h + sec_h + harm_h + tempo_h + tracks_view_h;
            let (full_grid_rect, _) =
                ui.allocate_exact_size(Vec2::new(grid_w, grid_h + scrollbar_h), Sense::hover());

            let grid_rect = Rect::from_min_max(
                full_grid_rect.min,
                Pos2::new(full_grid_rect.right(), full_grid_rect.top() + grid_h),
            );
            let timeline_left = grid_rect.left() + header_w;
            let timeline_right = (grid_rect.right() - vscroll_w).max(timeline_left + 120.0);
            let timeline_w = (timeline_right - timeline_left).max(120.0);

            let zoomed = if let Some((ptr, factor)) = super::consume_ctrl_wheel(ui, full_grid_rect) {
                let rel_x = (ptr.x - timeline_left).max(0.0);
                let anchor_beat = ui_state.timeline_scroll_beats + rel_x / ppb;
                ppb = (ppb * factor).clamp(12.0, 160.0);
                ui_state.pixels_per_beat = ppb;
                ui_state.timeline_scroll_beats = anchor_beat - rel_x / ppb;
                true
            } else {
                false
            };

            let view_beats = f64::from(timeline_w / ppb);
            let total_beats = (total_bars as f64 * bpb)
                .max(((playhead_beat + view_beats * 0.5) / bpb).ceil() * bpb);
            let max_scroll = (total_beats - view_beats).max(0.0) as f32;
            ui_state.timeline_scroll_beats = ui_state.timeline_scroll_beats.clamp(0.0, max_scroll);

            let ruler_top = grid_rect.top();
            let sec_top = ruler_top + ruler_h;
            let harm_top = sec_top + sec_h;
            let tempo_top = harm_top + harm_h;
            let tracks_top = tempo_top + tempo_h;
            let tracks_bot = grid_rect.bottom();

            let header_tl_rect = Rect::from_min_max(
                Pos2::new(timeline_left, ruler_top),
                Pos2::new(timeline_right, tracks_top),
            );
            let tracks_viewport_rect = Rect::from_min_max(
                Pos2::new(grid_rect.left(), tracks_top),
                Pos2::new(timeline_right, tracks_bot),
            );
            let tracks_tl_rect = Rect::from_min_max(
                Pos2::new(timeline_left, tracks_top),
                Pos2::new(timeline_right, tracks_bot),
            );
            let timeline_rect = Rect::from_min_max(
                Pos2::new(timeline_left, ruler_top),
                Pos2::new(timeline_right, tracks_bot),
            );

            // Handle horizontal scroll (Shift+wheel or horizontal trackpad) & track-only vertical scroll
            let wheel_delta = ui.input(|i| i.smooth_scroll_delta);
            let shift_held = ui.input(|i| i.modifiers.shift);
            let mut scrolled = zoomed;
            if ui.rect_contains_pointer(timeline_rect) {
                let horizontal_delta = if wheel_delta.x.abs() > 0.1 {
                    wheel_delta.x
                } else if shift_held && wheel_delta.y.abs() > 0.1 {
                    wheel_delta.y
                } else {
                    0.0
                };
                if horizontal_delta != 0.0 {
                    ui_state.timeline_scroll_beats =
                        (ui_state.timeline_scroll_beats - horizontal_delta / ppb).clamp(0.0, max_scroll);
                    scrolled = true;
                }
            }
            if ui.rect_contains_pointer(tracks_viewport_rect)
                && !shift_held
                && wheel_delta.y.abs() > 0.1
                && max_vscroll > 0.0
            {
                vscroll_y = (vscroll_y - wheel_delta.y).clamp(0.0, max_vscroll);
            }

            let scrollbar = Rect::from_min_max(
                Pos2::new(timeline_left, tracks_bot),
                Pos2::new(timeline_right, full_grid_rect.bottom()),
            );
            let sb_resp = ui.interact(scrollbar, ui.id().with("arr_hscroll"), Sense::click_and_drag());
            let thumb_w = (scrollbar.width() * (view_beats / total_beats).clamp(0.08, 1.0) as f32)
                .clamp(36.0, scrollbar.width());
            let thumb_travel = scrollbar.width() - thumb_w;
            let thumb_left = |offset: f32| {
                scrollbar.left() + thumb_travel * (offset / max_scroll.max(f32::EPSILON))
            };
            let grab_id = sb_resp.id.with("grab_offset");
            if max_scroll > 0.0
                && thumb_travel > 0.0
                && (sb_resp.dragged() || sb_resp.clicked())
                && let Some(pos) = sb_resp.interact_pointer_pos()
            {
                let initial_thumb_left = thumb_left(ui_state.timeline_scroll_beats);
                let press_x = ui.input(|i| i.pointer.press_origin().unwrap_or(pos).x);
                let grab = if sb_resp.drag_started() {
                    let offset = press_x - initial_thumb_left;
                    let grab = if (0.0..=thumb_w).contains(&offset) { offset } else { thumb_w * 0.5 };
                    ui.data_mut(|d| d.insert_temp(grab_id, grab));
                    grab
                } else if sb_resp.dragged() {
                    ui.data(|d| d.get_temp(grab_id)).unwrap_or(thumb_w * 0.5)
                } else {
                    thumb_w * 0.5
                };
                if sb_resp.dragged() || !(initial_thumb_left..=initial_thumb_left + thumb_w).contains(&pos.x) {
                    let fraction = ((pos.x - scrollbar.left() - grab) / thumb_travel).clamp(0.0, 1.0);
                    ui_state.timeline_scroll_beats = fraction * max_scroll;
                }
                scrolled = true;
            }

            let drag_state_id = ui.make_persistent_id("arrange_playhead_dragging");
            let primary_down = ui.input(|i| i.pointer.primary_down());
            let timeline_gesture = primary_down
                && (ui.rect_contains_pointer(timeline_rect)
                    || ui.data(|d| d.get_temp::<bool>(drag_state_id).unwrap_or(false))
                    || sb_resp.is_pointer_button_down_on());
            if audio.playing && !scrolled && !timeline_gesture {
                let offset = f64::from(ui_state.timeline_scroll_beats);
                if playhead_beat < offset || playhead_beat > offset + view_beats * 0.5 {
                    ui_state.timeline_scroll_beats =
                        ((playhead_beat - view_beats * 0.5) as f32).clamp(0.0, max_scroll);
                }
            }

            let scroll_b = ui_state.timeline_scroll_beats as f64;
            let beat_to_x = |b: f64| -> f32 { timeline_left + ((b - scroll_b) as f32) * ppb };
            let x_to_beat = |x: f32| -> f64 { (scroll_b + ((x - timeline_left) / ppb) as f64).max(0.0) };

            let p = ui.painter().clone();
            let p_hdr_tl = p.with_clip_rect(header_tl_rect);
            let p_tracks_tl = p.with_clip_rect(tracks_tl_rect);

            // Backgrounds
            p.rect_filled(
                Rect::from_min_max(grid_rect.min, Pos2::new(timeline_left, tracks_top)),
                0.0,
                SURFACE_SUBTLE,
            );
            p.rect_filled(header_tl_rect, 0.0, SURFACE_WHITE);
            p.rect_filled(tracks_viewport_rect, 0.0, SURFACE_WHITE);

            // Alternating bar shading + vertical bar/beat grid lines (Time signature aware)
            let first_bar = (scroll_b / bpb).floor().max(0.0) as usize;
            let last_bar = ((scroll_b + (timeline_w / ppb) as f64) / bpb).ceil() as usize + 1;
            let active_bar_idx = (playhead_beat / bpb).floor().max(0.0) as usize;
            let num_beats_in_bar = usize::from(ui_state.project.time_signature[0].max(1));
            let beat_unit = 4.0 / f64::from(ui_state.project.time_signature[1].max(1));

            for bar in first_bar..=last_bar {
                let b0 = bar as f64 * bpb;
                let b1 = (bar + 1) as f64 * bpb;
                let x0 = beat_to_x(b0);
                let x1 = beat_to_x(b1);

                // Active bar highlight column
                if bar == active_bar_idx {
                    let act_col = Color32::from_rgba_unmultiplied(14, 165, 233, 20);
                    p_hdr_tl.rect_filled(
                        Rect::from_min_max(Pos2::new(x0, ruler_top), Pos2::new(x1, tracks_top)),
                        0.0,
                        act_col,
                    );
                    p_tracks_tl.rect_filled(
                        Rect::from_min_max(Pos2::new(x0, tracks_top), Pos2::new(x1, tracks_bot)),
                        0.0,
                        act_col,
                    );
                } else if bar % 2 == 1 {
                    p_tracks_tl.rect_filled(
                        Rect::from_min_max(Pos2::new(x0, tracks_top), Pos2::new(x1, tracks_bot)),
                        0.0,
                        Color32::from_rgba_unmultiplied(248, 250, 252, 180),
                    );
                }

                // Strong bar line
                p_hdr_tl.line_segment(
                    [Pos2::new(x0, ruler_top), Pos2::new(x0, tracks_top)],
                    Stroke::new(1.0_f32, BORDER_SUBTLE),
                );
                p_tracks_tl.line_segment(
                    [Pos2::new(x0, tracks_top), Pos2::new(x0, tracks_bot)],
                    Stroke::new(1.0_f32, BORDER_SUBTLE),
                );
                // Bar number
                p_hdr_tl.text(
                    Pos2::new(x0 + 5.0, ruler_top + 4.0),
                    Align2::LEFT_TOP,
                    format!("{}", bar + 1),
                    theme::font_semibold(10.5),
                    if bar == active_bar_idx {
                        ACCENT_BLUE
                    } else {
                        TEXT_MUTED
                    },
                );

                // Sub-beat ticks aligned to numerator / denominator
                for beat_sub in 1..num_beats_in_bar {
                    let bx = beat_to_x(b0 + beat_sub as f64 * beat_unit);
                    p_hdr_tl.line_segment(
                        [
                            Pos2::new(bx, ruler_top + ruler_h - 6.0),
                            Pos2::new(bx, ruler_top + ruler_h),
                        ],
                        Stroke::new(1.0_f32, BORDER_STRONG),
                    );
                    p_tracks_tl.line_segment(
                        [Pos2::new(bx, tracks_top), Pos2::new(bx, tracks_bot)],
                        Stroke::new(1.0_f32, Color32::from_rgb(241, 245, 249)),
                    );
                }
            }

            // Loop region banner in ruler
            if let Some([ls, le]) = ui_state.project.loop_region {
                let lx0 = beat_to_x(ls).max(timeline_left);
                let lx1 = beat_to_x(le).min(timeline_right);
                if lx1 > lx0 + 2.0 {
                    let lr = Rect::from_min_max(
                        Pos2::new(lx0, ruler_top),
                        Pos2::new(lx1, ruler_top + 6.0),
                    );
                    p_hdr_tl.rect_filled(lr, 0.0, ACCENT_BLUE);
                }
            }

            // ── Top Left Corner Label ("TRACKS" | "BAR / BEAT") ──
            p.text(
                Pos2::new(grid_rect.left() + 12.0, ruler_top + ruler_h * 0.5),
                Align2::LEFT_CENTER,
                if is_ideas { "IDEAS" } else { "TRACKS" },
                theme::font_semibold(10.0),
                TEXT_FAINT,
            );
            p.text(
                Pos2::new(timeline_left - 10.0, ruler_top + ruler_h * 0.5),
                Align2::RIGHT_CENTER,
                "BAR / BEAT",
                theme::font_semibold(9.5),
                TEXT_FAINT,
            );

            // ── Drag states for timeline items & track height resize ──
            let drag_state_store = ui.make_persistent_id("arrange_timeline_drag_state");
            let mut active_drag =
                ui.data(|d| d.get_temp::<Option<TimelineDragKind>>(drag_state_store).flatten());
            let resize_track_store = ui.make_persistent_id("arrange_track_resize_drag");
            let mut active_track_resize =
                ui.data(|d| d.get_temp::<Option<TrackResizeDrag>>(resize_track_store).flatten());

            // ── Interactive Ruler (click & drag scrubs playhead + auto-scrolls) ──
            let ruler_tl_rect = Rect::from_min_max(
                Pos2::new(timeline_left, ruler_top),
                Pos2::new(timeline_right, ruler_top + ruler_h),
            );
            let ruler_resp = ui
                .interact(ruler_tl_rect, ui.id().with("arrange_ruler"), Sense::click_and_drag())
                .on_hover_text("Click or drag to move playhead");

            let playhead_x = beat_to_x(playhead_beat);
            let pointer_pos = ui.input(|i| i.pointer.latest_pos());
            let press_pos = ui.input(|i| i.pointer.press_origin()).or(pointer_pos);
            let primary_pressed = ui.input(|i| i.pointer.primary_pressed());
            let mut is_scrubbing = ui.data(|d| d.get_temp::<bool>(drag_state_id).unwrap_or(false));

            if ruler_resp.drag_started() || ruler_resp.clicked() {
                is_scrubbing = true;
            } else if primary_pressed && active_drag.is_none() && active_track_resize.is_none()
                && let Some(pos) = pointer_pos
                    && timeline_rect.contains(pos) && (pos.x - playhead_x).abs() <= 7.0 {
                        is_scrubbing = true;
                    }
            if !primary_down && !ruler_resp.clicked() {
                is_scrubbing = false;
            }
            ui.data_mut(|d| d.insert_temp(drag_state_id, is_scrubbing));

            if is_scrubbing
                && let Some(pos) = pointer_pos {
                    if pos.x < timeline_left + 26.0 {
                        ui_state.timeline_scroll_beats =
                            (ui_state.timeline_scroll_beats - 0.35).max(0.0);
                    } else if pos.x > timeline_right - 26.0 {
                        ui_state.timeline_scroll_beats =
                            (ui_state.timeline_scroll_beats + 0.35).min(max_scroll);
                    }
                    let clamped_x = pos.x.clamp(timeline_left, timeline_right);
                    let raw_beat = (ui_state.timeline_scroll_beats as f64
                        + ((clamped_x - timeline_left) / ppb) as f64)
                        .max(0.0);
                    let target_beat = if ui_state.snap_enabled
                        && !ui.input(|i| i.modifiers.alt)
                        && ruler_resp.clicked()
                    {
                        let step = ui_state.snap_beats.max(0.0625);
                        (raw_beat / step).round() * step
                    } else {
                        raw_beat
                    };
                    actions.push(UiAction::SetPlaybackStart(target_beat));
                    actions.push(UiAction::Seek(target_beat));
                }

            let pointer_tool = is_ideas || ui_state.timeline_tool == TimelineTool::Pointer;
            let snap_on = ui_state.snap_enabled && !ui.input(|i| i.modifiers.alt);

            // ── Song Sections Lane (Pinned) ──
            p.line_segment(
                [Pos2::new(grid_rect.left(), sec_top), Pos2::new(timeline_right, sec_top)],
                Stroke::new(1.0_f32, BORDER_SUBTLE),
            );
            p.text(
                Pos2::new(grid_rect.left() + 12.0, sec_top + sec_h * 0.5),
                Align2::LEFT_CENTER,
                "SECTIONS",
                theme::font_semibold(10.0),
                TEXT_MUTED,
            );
            let add_sec_rect = Rect::from_min_size(
                Pos2::new(timeline_left - 54.0, sec_top + 3.0),
                Vec2::new(46.0, 17.0),
            );
            let add_sec_resp = ui.interact(add_sec_rect, ui.id().with("arr_add_sec_btn"), Sense::click());
            p.rect_filled(
                add_sec_rect,
                CornerRadius::same(5),
                if add_sec_resp.hovered() {
                    ACCENT_BLUE_SOFT
                } else {
                    SURFACE_WHITE
                },
            );
            p.rect_stroke(
                add_sec_rect,
                CornerRadius::same(5),
                Stroke::new(1.0_f32, BORDER_SUBTLE),
                StrokeKind::Inside,
            );
            p.text(
                add_sec_rect.center(),
                Align2::CENTER_CENTER,
                "+ Sec",
                theme::font_semibold(9.5),
                ACCENT_BLUE,
            );
            if add_sec_resp.clicked() {
                add_new_section(ui_state, bpb * 4.0, None, actions);
            }

            let sections = ui_state.project.sections.clone();
            for sec in &sections {
                let x0 = beat_to_x(sec.start_beat);
                let x1 = beat_to_x(sec.start_beat + sec.length_beats);
                if x1 < timeline_left || x0 > timeline_right {
                    continue;
                }
                let vx0 = x0.max(timeline_left);
                let vx1 = x1.min(timeline_right);
                if vx1 - vx0 < 4.0 {
                    continue;
                }
                let sr = Rect::from_min_max(
                    Pos2::new(vx0 + 1.0, sec_top + 2.0),
                    Pos2::new(vx1 - 1.0, sec_top + sec_h - 2.0),
                );
                let selected = ui_state.selected_section == Some(sec.id);
                let s_resp = ui.interact(sr, ui.id().with(("arr_sec", sec.id)), Sense::click_and_drag());
                let edge_w = (sr.width() * 0.30).clamp(6.0, 12.0);
                let left_edge_vis = x0 >= timeline_left - 2.0;
                let right_edge_vis = x1 <= timeline_right + 2.0;
                let hover_pos = pointer_pos.filter(|pt| sr.expand2(Vec2::new(4.0, 0.0)).contains(*pt));
                let near_right = right_edge_vis
                    && hover_pos.is_some_and(|pt| (sr.right() - pt.x).abs() <= edge_w);
                let near_left = !near_right
                    && left_edge_vis
                    && hover_pos.is_some_and(|pt| (pt.x - sr.left()).abs() <= edge_w);

                p_hdr_tl.rect_filled(
                    sr,
                    CornerRadius::same(5),
                    if selected {
                        ACCENT_BLUE_SOFT
                    } else {
                        Color32::from_rgb(239, 246, 255)
                    },
                );
                p_hdr_tl.rect_stroke(
                    sr,
                    CornerRadius::same(5),
                    Stroke::new(1.0_f32, if selected { ACCENT_BLUE } else { ACCENT_BLUE_BORDER }),
                    StrokeKind::Inside,
                );
                if !sec.locked && s_resp.hovered() && (near_left || near_right) {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                    let ex = if near_left { sr.left() + 1.5 } else { sr.right() - 1.5 };
                    p_hdr_tl.line_segment(
                        [Pos2::new(ex, sr.top() + 3.0), Pos2::new(ex, sr.bottom() - 3.0)],
                        Stroke::new(2.0_f32, ACCENT_BLUE),
                    );
                }
                p_hdr_tl.with_clip_rect(sr.shrink(3.0)).text(
                    Pos2::new(sr.left() + 6.0, sr.center().y),
                    Align2::LEFT_CENTER,
                    &sec.name,
                    theme::font_semibold(10.5),
                    if selected { ACCENT_BLUE } else { TEXT_PRIMARY },
                );

                if s_resp.drag_started() && !sec.locked {
                    ui_state.selected_section = Some(sec.id);
                    ui_state.checkpoint();
                    let press_in_sec =
                        press_pos.filter(|pt| sr.expand2(Vec2::new(6.0, 3.0)).contains(*pt));
                    let drag_near_right = right_edge_vis
                        && press_in_sec.is_some_and(|pt| (sr.right() - pt.x).abs() <= edge_w);
                    let drag_near_left = !drag_near_right
                        && left_edge_vis
                        && press_in_sec.is_some_and(|pt| (pt.x - sr.left()).abs() <= edge_w);
                    if drag_near_right {
                        active_drag = Some(TimelineDragKind::SectionResizeRight {
                            sec_id: sec.id,
                            anchor_start: sec.start_beat,
                        });
                    } else if drag_near_left {
                        active_drag = Some(TimelineDragKind::SectionResizeLeft {
                            sec_id: sec.id,
                            anchor_end: sec.start_beat + sec.length_beats,
                        });
                    } else {
                        let grab_beat = s_resp
                            .interact_pointer_pos()
                            .map(|pt| x_to_beat(pt.x))
                            .unwrap_or(sec.start_beat);
                        active_drag = Some(TimelineDragKind::SectionMove {
                            sec_id: sec.id,
                            grab_offset_beats: (grab_beat - sec.start_beat).max(0.0),
                        });
                    }
                }
                if s_resp.clicked() {
                    ui_state.selected_section = Some(sec.id);
                    actions.push(UiAction::Seek(sec.start_beat));
                }
                if s_resp.double_clicked() {
                    ui_state.selected_section = Some(sec.id);
                    ui_state.open_song();
                }
                let sec_freeze_info = ui_state.selected_track.and_then(|sel_tid| {
                    ui_state.project.find_track(sel_tid).and_then(|t| {
                        if t.kind == TrackKind::Midi && t.has_instrument() {
                            let frozen = t.region_caches.iter().any(|rc| {
                                rc.kind == crate::model::RegionCacheKind::Section
                                    && rc.region_id == sec.id
                            });
                            Some((sel_tid, t.name.clone(), frozen))
                        } else {
                            None
                        }
                    })
                });
                s_resp.context_menu(|ui| {
                    if ui.button("Edit in Song Tab").clicked() {
                        ui_state.selected_section = Some(sec.id);
                        ui_state.open_song();
                        ui.close();
                    }
                    if ui.button("Duplicate Section").clicked() {
                        actions.push(UiAction::DuplicateSection {
                            section: sec.id,
                            start_beat: sec.start_beat + sec.length_beats,
                            variation: ui_state.song_variation,
                        });
                        ui.close();
                    }
                    if let Some((sel_tid, ref sel_name, has_sec_cache)) = sec_freeze_info {
                        let label = if has_sec_cache {
                            format!("Unfreeze Section ({sel_name})")
                        } else {
                            format!("Freeze Section ({sel_name})")
                        };
                        if ui.button(label).clicked() {
                            if has_sec_cache {
                                actions.push(UiAction::UnfreezeRegion {
                                    track: sel_tid,
                                    region_id: sec.id,
                                });
                            } else {
                                actions.push(UiAction::FreezeRegion {
                                    track: sel_tid,
                                    kind: crate::model::RegionCacheKind::Section,
                                    region_id: sec.id,
                                    start_beat: sec.start_beat,
                                    end_beat: sec.start_beat + sec.length_beats,
                                });
                            }
                            ui.close();
                        }
                    }
                    if ui
                        .button(if sec.locked { "Unlock Section" } else { "Lock Section" })
                        .clicked()
                    {
                        ui_state.checkpoint();
                        if let Some(s) = ui_state.project.sections.iter_mut().find(|s| s.id == sec.id) {
                            s.locked = !s.locked;
                        }
                        ui_state.project_changed();
                        actions.push(UiAction::ProjectChanged);
                        ui.close();
                    }
                    if ui.button("Delete Section").clicked() {
                        ui_state.checkpoint();
                        ui_state.project.sections.retain(|s| s.id != sec.id);
                        ui_state.project.prune_raw_ideas();
                        if ui_state.selected_section == Some(sec.id) {
                            ui_state.selected_section = None;
                        }
                        ui_state.project_changed();
                        actions.push(UiAction::ProjectChanged);
                        ui.close();
                    }
                });
            }

            // ── Harmony Lane (Pinned) ──
            p.line_segment(
                [Pos2::new(grid_rect.left(), harm_top), Pos2::new(timeline_right, harm_top)],
                Stroke::new(1.0_f32, BORDER_SUBTLE),
            );
            p.text(
                Pos2::new(grid_rect.left() + 12.0, harm_top + harm_h * 0.5),
                Align2::LEFT_CENTER,
                "HARMONY",
                theme::font_semibold(10.0),
                TEXT_MUTED,
            );
            let map_rect = Rect::from_min_size(
                Pos2::new(timeline_left - 54.0, harm_top + 4.0),
                Vec2::new(46.0, 18.0),
            );
            let map_resp = ui.interact(map_rect, ui.id().with("arr_harm_map_btn"), Sense::click());
            p.rect_filled(
                map_rect,
                CornerRadius::same(5),
                if map_resp.hovered() {
                    Color32::from_rgb(237, 233, 254)
                } else {
                    SURFACE_WHITE
                },
            );
            p.rect_stroke(
                map_rect,
                CornerRadius::same(5),
                Stroke::new(1.0_f32, BORDER_SUBTLE),
                StrokeKind::Inside,
            );
            p.text(
                map_rect.center(),
                Align2::CENTER_CENTER,
                "Map",
                theme::font_semibold(9.5),
                ACCENT_PURPLE,
            );
            if map_resp.clicked() {
                ui_state.chord_map.open = true;
            }

            let harm_tl_rect = Rect::from_min_max(
                Pos2::new(timeline_left, harm_top),
                Pos2::new(timeline_right, tempo_top),
            );
            let harm_lane_resp =
                ui.interact(harm_tl_rect, ui.id().with("arr_harm_lane"), Sense::click());

            let harmony_events = ui_state.project.harmony.clone();
            let mut any_harm_hovered = false;
            for ev in &harmony_events {
                let x0 = beat_to_x(ev.start_beat);
                let x1 = beat_to_x(ev.start_beat + ev.length_beats);
                if x1 < timeline_left || x0 > timeline_right {
                    continue;
                }
                let vx0 = x0.max(timeline_left);
                let vx1 = x1.min(timeline_right);
                if vx1 - vx0 < 4.0 {
                    continue;
                }
                let hr = Rect::from_min_max(
                    Pos2::new(vx0 + 1.0, harm_top + 3.0),
                    Pos2::new(vx1 - 1.0, harm_top + harm_h - 3.0),
                );
                let h_resp = ui.interact(hr, ui.id().with(("arr_harm_ev", ev.id)), Sense::click_and_drag());
                if h_resp.hovered() {
                    any_harm_hovered = true;
                }
                let edge_w = (hr.width() * 0.30).clamp(6.0, 12.0);
                let left_edge_vis = x0 >= timeline_left - 2.0;
                let right_edge_vis = x1 <= timeline_right + 2.0;
                let hover_pos = pointer_pos.filter(|pt| hr.expand2(Vec2::new(4.0, 0.0)).contains(*pt));
                let near_right = right_edge_vis
                    && hover_pos.is_some_and(|pt| (hr.right() - pt.x).abs() <= edge_w);
                let near_left = !near_right
                    && left_edge_vis
                    && hover_pos.is_some_and(|pt| (pt.x - hr.left()).abs() <= edge_w);

                p_hdr_tl.rect_filled(hr, CornerRadius::same(5), Color32::from_rgb(237, 233, 254));
                p_hdr_tl.rect_stroke(
                    hr,
                    CornerRadius::same(5),
                    Stroke::new(1.0_f32, Color32::from_rgb(196, 181, 253)),
                    StrokeKind::Inside,
                );
                if !ev.locked && h_resp.hovered() && (near_left || near_right) {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                    let ex = if near_left { hr.left() + 1.5 } else { hr.right() - 1.5 };
                    p_hdr_tl.line_segment(
                        [Pos2::new(ex, hr.top() + 3.0), Pos2::new(ex, hr.bottom() - 3.0)],
                        Stroke::new(2.0_f32, ACCENT_PURPLE),
                    );
                }
                let label = if !ev.name.trim().is_empty() {
                    ev.name.as_str()
                } else {
                    ev.chord
                        .as_ref()
                        .map(|c| c.roman.as_str())
                        .unwrap_or("Chord")
                };
                p_hdr_tl.with_clip_rect(hr.shrink(3.0)).text(
                    Pos2::new(hr.left() + 6.0, hr.center().y),
                    Align2::LEFT_CENTER,
                    label,
                    theme::font_semibold(10.5),
                    ACCENT_PURPLE,
                );

                if h_resp.drag_started() && !ev.locked {
                    ui_state.checkpoint();
                    let press_in_ev =
                        press_pos.filter(|pt| hr.expand2(Vec2::new(6.0, 3.0)).contains(*pt));
                    let drag_near_right = right_edge_vis
                        && press_in_ev.is_some_and(|pt| (hr.right() - pt.x).abs() <= edge_w);
                    let drag_near_left = !drag_near_right
                        && left_edge_vis
                        && press_in_ev.is_some_and(|pt| (pt.x - hr.left()).abs() <= edge_w);
                    if drag_near_right {
                        active_drag = Some(TimelineDragKind::HarmonyResizeRight {
                            ev_id: ev.id,
                            anchor_start: ev.start_beat,
                        });
                    } else if drag_near_left {
                        active_drag = Some(TimelineDragKind::HarmonyResizeLeft {
                            ev_id: ev.id,
                            anchor_end: ev.start_beat + ev.length_beats,
                        });
                    } else {
                        let grab_beat = h_resp
                            .interact_pointer_pos()
                            .map(|pt| x_to_beat(pt.x))
                            .unwrap_or(ev.start_beat);
                        active_drag = Some(TimelineDragKind::HarmonyMove {
                            ev_id: ev.id,
                            grab_offset_beats: (grab_beat - ev.start_beat).max(0.0),
                        });
                    }
                }
                if h_resp.clicked() {
                    ui_state.open_harmony();
                }
                h_resp.context_menu(|ui| {
                    if ui.button("Open Harmony Editor").clicked() {
                        ui_state.open_harmony();
                        ui.close();
                    }
                    if ui
                        .button(if ev.locked { "Unlock Chord" } else { "Lock Chord" })
                        .clicked()
                    {
                        ui_state.checkpoint();
                        if let Some(e) = ui_state.project.harmony.iter_mut().find(|e| e.id == ev.id) {
                            e.locked = !e.locked;
                        }
                        ui_state.project_changed();
                        actions.push(UiAction::ProjectChanged);
                        ui.close();
                    }
                    if ui.button("Delete Chord").clicked() {
                        ui_state.checkpoint();
                        ui_state.project.harmony.retain(|e| e.id != ev.id);
                        ui_state.project_changed();
                        actions.push(UiAction::ProjectChanged);
                        ui.close();
                    }
                });
            }
            if harm_lane_resp.double_clicked() && !any_harm_hovered {
                let click_beat = harm_lane_resp
                    .interact_pointer_pos()
                    .map(|pt| x_to_beat(pt.x))
                    .unwrap_or(audio.position_beats);
                let bar_start = ((click_beat / bpb).floor().max(0.0)) * bpb;
                ui_state.checkpoint();
                ui_state.project.harmony.push(crate::model::HarmonyEvent {
                    id: Uuid::new_v4(),
                    name: "C".to_string(),
                    start_beat: bar_start,
                    length_beats: bpb,
                    locked: false,
                    chord: None,
                });
                ui_state.project_changed();
                actions.push(UiAction::ProjectChanged);
            }

            // ── Tempo Automation Lane (Pinned) ──
            if ui_state.show_tempo_lane && tempo_h > 0.0 {
                p.line_segment(
                    [Pos2::new(grid_rect.left(), tempo_top), Pos2::new(timeline_right, tempo_top)],
                    Stroke::new(1.0_f32, BORDER_SUBTLE),
                );
                let tempo_tl_rect = Rect::from_min_max(
                    Pos2::new(timeline_left, tempo_top),
                    Pos2::new(timeline_right, tracks_top),
                );
                p_hdr_tl.rect_filled(
                    tempo_tl_rect,
                    0.0,
                    Color32::from_rgb(248, 251, 255),
                );
                p.text(
                    Pos2::new(grid_rect.left() + 12.0, tempo_top + tempo_h * 0.5),
                    Align2::LEFT_CENTER,
                    "TEMPO",
                    theme::font_semibold(10.0),
                    TEXT_MUTED,
                );
                p.text(
                    Pos2::new(grid_rect.left() + 62.0, tempo_top + tempo_h * 0.5),
                    Align2::LEFT_CENTER,
                    format!("{:.0}", ui_state.project.bpm),
                    theme::font_mono(9.5),
                    TEXT_FAINT,
                );

                let add_pt_rect = Rect::from_min_size(
                    Pos2::new(timeline_left - 54.0, tempo_top + (tempo_h - 18.0) * 0.5),
                    Vec2::new(46.0, 18.0),
                );
                let add_pt_resp =
                    ui.interact(add_pt_rect, ui.id().with("arr_tempo_add_pt"), Sense::click());
                p.rect_filled(
                    add_pt_rect,
                    CornerRadius::same(5),
                    if add_pt_resp.hovered() { ACCENT_BLUE_SOFT } else { SURFACE_WHITE },
                );
                p.rect_stroke(
                    add_pt_rect,
                    CornerRadius::same(5),
                    Stroke::new(1.0_f32, BORDER_SUBTLE),
                    StrokeKind::Inside,
                );
                p.text(
                    add_pt_rect.center(),
                    Align2::CENTER_CENTER,
                    "+ Pt",
                    theme::font_semibold(9.5),
                    ACCENT_BLUE,
                );
                if add_pt_resp
                    .on_hover_text("Add tempo automation point at playhead")
                    .clicked()
                {
                    let mut beat = snap_round(audio.position_beats.max(0.0), snap_on, ui_state.snap_beats);
                    while ui_state.project.tempo_map.iter().any(|pt| (pt.beat - beat).abs() < 0.05) {
                        beat += 0.25;
                    }
                    let cur_bpm = ui_state.project.tempo_timeline().tempo_at(beat);
                    ui_state.checkpoint();
                    let point = crate::tempo::TempoPoint::new(beat, cur_bpm, crate::tempo::TempoCurve::Linear);
                    edit_tempo_lane(ui_state, actions, |points| points.push(point));
                }

                let tempo_lane_resp = ui.interact(
                    tempo_tl_rect,
                    ui.id().with("arr_tempo_lane"),
                    Sense::click(),
                );
                let y_top = tempo_top + 5.0;
                let y_bot = tracks_top - 5.0;
                let y_span = (y_bot - y_top).max(1.0);
                let bpm_to_y = |bpm: f64| -> f32 {
                    let norm = ((bpm - 40.0) / 200.0).clamp(0.0, 1.0) as f32;
                    y_bot - norm * y_span
                };
                let y_to_bpm = |y: f32| -> f64 {
                    let norm = ((y_bot - y) / y_span).clamp(0.0, 1.0) as f64;
                    ((40.0 + norm * 200.0) * 2.0).round() / 2.0
                };

                let base_y = bpm_to_y(ui_state.project.bpm);
                p_hdr_tl.line_segment(
                    [Pos2::new(timeline_left, base_y), Pos2::new(timeline_right, base_y)],
                    Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(148, 163, 184, 70)),
                );

                let tempo_tl = ui_state.project.tempo_timeline();
                let start_b = x_to_beat(timeline_left).max(0.0);
                let end_b = x_to_beat(timeline_right).max(start_b + 0.01);
                let px_steps = ((timeline_w / 8.0).ceil() as usize).clamp(16, 128);
                let mut sample_beats = Vec::with_capacity(px_steps + ui_state.project.tempo_map.len() * 3 + 2);
                for step in 0..=px_steps {
                    let frac = (step as f64) / (px_steps as f64);
                    sample_beats.push(start_b + (end_b - start_b) * frac);
                }
                for pt in &ui_state.project.tempo_map {
                    if pt.beat >= start_b && pt.beat <= end_b {
                        if pt.beat > 0.0005 {
                            sample_beats.push((pt.beat - 0.0005).max(start_b));
                        }
                        sample_beats.push(pt.beat);
                        sample_beats.push((pt.beat + 0.0005).min(end_b));
                    }
                }
                sample_beats.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                sample_beats.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
                let curve_pts: Vec<Pos2> = sample_beats
                    .iter()
                    .map(|&b| Pos2::new(beat_to_x(b), bpm_to_y(tempo_tl.tempo_at(b))))
                    .collect();
                if curve_pts.len() >= 2 {
                    p_hdr_tl.add(egui::Shape::line(curve_pts, Stroke::new(1.75_f32, ACCENT_BLUE)));
                }

                let tempo_points = ui_state.project.tempo_map.clone();
                let mut any_tempo_pt_hovered = false;
                for pt in &tempo_points {
                    let px = beat_to_x(pt.beat);
                    if px < timeline_left - 8.0 || px > timeline_right + 8.0 {
                        continue;
                    }
                    let py = bpm_to_y(pt.bpm);
                    let pos = Pos2::new(px, py);
                    let hit = Rect::from_center_size(pos, Vec2::new(14.0, 14.0));
                    let pt_resp =
                        ui.interact(hit, ui.id().with(("arr_tempo_pt", pt.id)), Sense::click_and_drag());
                    let is_hot = pt_resp.hovered() || pt_resp.dragged();
                    if is_hot {
                        any_tempo_pt_hovered = true;
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                    }
                    let stroke_col = match pt.curve {
                        crate::tempo::TempoCurve::Step => ACCENT_AMBER,
                        crate::tempo::TempoCurve::Linear => ACCENT_BLUE,
                    };
                    p_hdr_tl.circle_filled(pos, if is_hot { 4.5 } else { 3.5 }, SURFACE_WHITE);
                    p_hdr_tl.circle_stroke(pos, if is_hot { 4.5 } else { 3.5 }, Stroke::new(1.75_f32, stroke_col));

                    if pt_resp.drag_started() {
                        ui_state.checkpoint();
                        active_drag = Some(TimelineDragKind::TempoPointDrag { point_id: pt.id });
                    }
                    pt_resp.clone().on_hover_text(format!(
                        "{:.1} BPM @ beat {:.2} ({:?})\nDrag to move · Right-click for curve or delete",
                        pt.bpm, pt.beat, pt.curve
                    ));
                    pt_resp.context_menu(|ui| {
                        let is_linear = pt.curve == crate::tempo::TempoCurve::Linear;
                        if ui
                            .button(if is_linear {
                                "Switch Curve to Step (Jump)"
                            } else {
                                "Switch Curve to Linear (Ramp)"
                            })
                            .clicked()
                        {
                            ui_state.checkpoint();
                            edit_tempo_lane(ui_state, actions, |points| {
                                if let Some(p) = points.iter_mut().find(|p| p.id == pt.id) {
                                    p.curve = if is_linear {
                                        crate::tempo::TempoCurve::Step
                                    } else {
                                        crate::tempo::TempoCurve::Linear
                                    };
                                }
                            });
                            ui.close();
                        }
                        if ui.button(format!("Match Base BPM ({:.0})", ui_state.project.bpm)).clicked() {
                            ui_state.checkpoint();
                            let base = ui_state.project.bpm;
                            edit_tempo_lane(ui_state, actions, |points| {
                                if let Some(p) = points.iter_mut().find(|p| p.id == pt.id) {
                                    p.bpm = base;
                                }
                            });
                            ui.close();
                        }
                        ui.separator();
                        if ui.button("Delete Tempo Point").clicked() {
                            ui_state.checkpoint();
                            edit_tempo_lane(ui_state, actions, |points| points.retain(|p| p.id != pt.id));
                            ui.close();
                        }
                    });
                }

                if tempo_lane_resp.double_clicked()
                    && !any_tempo_pt_hovered
                    && let Some(pos) = tempo_lane_resp.interact_pointer_pos()
                {
                    let mut beat = snap_round(x_to_beat(pos.x), snap_on, ui_state.snap_beats).max(0.0);
                    while ui_state.project.tempo_map.iter().any(|pt| (pt.beat - beat).abs() < 0.05) {
                        beat += 0.25;
                    }
                    let bpm = y_to_bpm(pos.y).clamp(crate::tempo::MIN_BPM, crate::tempo::MAX_BPM);
                    ui_state.checkpoint();
                    let point = crate::tempo::TempoPoint::new(beat, bpm, crate::tempo::TempoCurve::Linear);
                    edit_tempo_lane(ui_state, actions, |points| points.push(point));
                }

                tempo_lane_resp.context_menu(|ui| {
                    if ui.button("Add Tempo Point at Playhead").clicked() {
                        let mut beat =
                            snap_round(audio.position_beats.max(0.0), snap_on, ui_state.snap_beats);
                        while ui_state.project.tempo_map.iter().any(|pt| (pt.beat - beat).abs() < 0.05) {
                            beat += 0.25;
                        }
                        let cur_bpm = ui_state.project.tempo_timeline().tempo_at(beat);
                        ui_state.checkpoint();
                        let point = crate::tempo::TempoPoint::new(beat, cur_bpm, crate::tempo::TempoCurve::Linear);
                        edit_tempo_lane(ui_state, actions, |points| points.push(point));
                        ui.close();
                    }
                    if ui
                        .add_enabled(
                            !ui_state.project.tempo_map.is_empty(),
                            egui::Button::new("Clear All Tempo Points"),
                        )
                        .clicked()
                    {
                        ui_state.checkpoint();
                        edit_tempo_lane(ui_state, actions, Vec::clear);
                        ui.close();
                    }
                });
            }

            p.line_segment(
                [Pos2::new(grid_rect.left(), tracks_top), Pos2::new(timeline_right, tracks_top)],
                Stroke::new(1.0_f32, BORDER_SUBTLE),
            );

            // ── Track Rows Inside Clipped Track-Only Vertical Scroll Viewport ──
            let mut row_bounds: Vec<(Uuid, f32, f32)> = Vec::with_capacity(visible_tracks.len());
            let list_heading = Rect::from_min_max(grid_rect.min, Pos2::new(timeline_left, sec_top));
            // Header controls and resize handles own primary gestures. Resolve a
            // secondary click against the visible rows and clips in paint order.
            let context_click = ui.input(|i| i.pointer.secondary_clicked().then(|| i.pointer.interact_pos()).flatten())
                .filter(|_| ui.is_enabled() && (ui.rect_contains_pointer(tracks_viewport_rect) || ui.rect_contains_pointer(list_heading)));
            let bar_at = |x| (x_to_beat(x) / bpb).floor() * bpb;
            let mut menu_target = context_click.map(|pos| TrackMenuTarget::Background {
                bar_start: (pos.x >= timeline_left).then(|| bar_at(pos.x)),
            });
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(tracks_viewport_rect)
                    .layout(egui::Layout::top_down(Align::Min)),
                |ui| {
                    ui.set_clip_rect(tracks_viewport_rect.intersect(ui.clip_rect()));
                    let pt_vp = ui.painter().clone();
                    let pt_tl = pt_vp.with_clip_rect(tracks_tl_rect);

                    if visible_tracks.is_empty() {
                        let mut empty_rect = Rect::from_min_max(
                            Pos2::new(grid_rect.left(), tracks_top),
                            Pos2::new(timeline_right, (tracks_top + default_track_h).min(tracks_bot)),
                        );
                        let hint = if is_ideas {
                            "Double-click to add an Idea track"
                        } else {
                            "Double-click to add a MIDI clip"
                        };
                        if !is_ideas {
                            let header = Rect::from_min_max(
                                empty_rect.min,
                                Pos2::new(timeline_left, empty_rect.bottom()),
                            );
                            ui.scope_builder(
                                egui::UiBuilder::new()
                                    .max_rect(header.shrink2(Vec2::new(6.0, 0.0)))
                                    .layout(egui::Layout::top_down(Align::Min)),
                                |ui| {
                                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 3.0);
                                    ui.add_space(2.0);
                                    ui.label(theme::text_semibold("Guitar DI", 12.0, TEXT_PRIMARY));
                                    ui.horizontal(|ui| {
                                        if let Some(action) = super::guitar_di_inputs(ui, audio) {
                                            actions.push(action);
                                        }
                                    });
                                },
                            );
                            empty_rect.min.x = timeline_left;
                        }
                        pt_vp.text(
                            empty_rect.center(),
                            Align2::CENTER_CENTER,
                            hint,
                            theme::font_regular(12.0),
                            TEXT_MUTED,
                        );
                        let empty_hitbox = if is_ideas { tracks_viewport_rect } else { empty_rect };
                        let empty_resp = ui.interact(
                            empty_hitbox,
                            ui.id().with("arr_empty_lane"),
                            Sense::click(),
                        );
                        if empty_resp.double_clicked() {
                            if is_ideas {
                                add_idea_track(ui_state, actions);
                            } else {
                                create_empty_midi_clip_at(ui_state, None, 0.0, bpb, actions);
                            }
                        }
                    }

                    let mut cur_y = tracks_top - vscroll_y;
                    let clip_timeline = ui_state.project.tempo_timeline();
                    for (row_idx, (_, track)) in visible_tracks.iter().enumerate() {
                        let clip_h = track_heights
                            .get(&track.id)
                            .copied()
                            .unwrap_or(default_track_h)
                            .clamp(min_track_h, max_track_h);
                        let active_auto_lane = track.automation.iter().find(|l| l.visible).cloned();
                        let auto_h = if active_auto_lane.is_some() {
                            AUTO_LANE_H
                        } else {
                            0.0
                        };
                        let _th = clip_h + auto_h;
                        let y0 = cur_y;
                        let clip_y1 = y0 + clip_h;
                        let y1 = clip_y1 + auto_h;
                        cur_y = y1;
                        row_bounds.push((track.id, y0, y1));

                        let vis_y0 = y0.max(tracks_viewport_rect.top());
                        let vis_y1 = y1.min(tracks_viewport_rect.bottom());
                        if vis_y1 <= vis_y0 + 1.0 {
                            continue;
                        }
                        if let Some(pos) = context_click.filter(|p| p.y >= vis_y0 && p.y < vis_y1) {
                            menu_target = if pos.x < timeline_left {
                                Some(TrackMenuTarget::Header(track.id))
                            } else if pos.y < clip_y1 {
                                Some(TrackMenuTarget::Lane { track: track.id, bar_start: bar_at(pos.x) })
                            } else {
                                None // The automation lane and its points have their own menus.
                            };
                        }

                        let row_selected = ui_state.selected_track == Some(track.id);
                        let full_header_rect = Rect::from_min_max(
                            Pos2::new(grid_rect.left(), y0),
                            Pos2::new(timeline_left, clip_y1),
                        );
                        let vis_clip_y1 = clip_y1.min(tracks_viewport_rect.bottom());
                        let vis_header_rect = Rect::from_min_max(
                            Pos2::new(grid_rect.left(), vis_y0),
                            Pos2::new(timeline_left, vis_clip_y1.max(vis_y0)),
                        );
                        let vis_lane_rect = Rect::from_min_max(
                            Pos2::new(timeline_left, vis_y0),
                            Pos2::new(timeline_right, vis_clip_y1.max(vis_y0)),
                        );

                        // Row divider line
                        pt_vp.line_segment(
                            [Pos2::new(grid_rect.left(), y0), Pos2::new(timeline_right, y0)],
                            Stroke::new(1.0_f32, BORDER_SUBTLE),
                        );

                        let h_bg = if row_selected {
                            Color32::from_rgb(239, 246, 255)
                        } else if row_idx % 2 == 1 {
                            SURFACE_SUBTLE
                        } else {
                            SURFACE_WHITE
                        };
                        pt_vp.rect_filled(full_header_rect, 0.0, h_bg);

                        if row_selected {
                            pt_tl.rect_filled(
                                vis_lane_rect,
                                0.0,
                                Color32::from_rgba_unmultiplied(239, 246, 255, 70),
                            );
                        }

                        let (bar_color, badge_bg, badge_fg, badge_txt) = match track.kind {
                            TrackKind::Midi => (
                                ACCENT_PURPLE,
                                Color32::from_rgb(237, 233, 254),
                                ACCENT_PURPLE,
                                if track.external_drum_pad.is_some() {
                                    "PAD"
                                } else {
                                    "MIDI"
                                },
                            ),
                            TrackKind::Audio => (
                                ACCENT_CYAN,
                                Color32::from_rgb(224, 242, 254),
                                ACCENT_CYAN,
                                "AUDIO",
                            ),
                            TrackKind::Idea => (
                                ACCENT_AMBER,
                                Color32::from_rgb(254, 243, 199),
                                ACCENT_AMBER,
                                "IDEA",
                            ),
                        };
                        let stripe = Rect::from_min_size(
                            Pos2::new(full_header_rect.left() + 6.0, y0 + 7.0),
                            Vec2::new(4.0, (clip_h - 14.0).max(8.0)),
                        );
                        pt_vp.rect_filled(stripe, CornerRadius::same(2), bar_color);

                        let hdr_resp = ui.interact(
                            vis_header_rect,
                            ui.id().with(("arr_hdr", track.id)),
                            Sense::click(),
                        );

                        let name_clip = Rect::from_min_max(
                            Pos2::new(full_header_rect.left() + 14.0, y0 + 4.0),
                            Pos2::new(full_header_rect.right() - 48.0, y0 + 21.0),
                        );
                        pt_vp.with_clip_rect(name_clip).text(
                            Pos2::new(full_header_rect.left() + 15.0, y0 + 13.0),
                            Align2::LEFT_CENTER,
                            &track.name,
                            theme::font_semibold(12.0),
                            TEXT_PRIMARY,
                        );
                        let badge_rect = Rect::from_min_size(
                            Pos2::new(full_header_rect.right() - 44.0, y0 + 5.0),
                            Vec2::new(36.0, 15.0),
                        );
                        pt_vp.rect_filled(badge_rect, CornerRadius::same(4), badge_bg);
                        pt_vp.text(
                            badge_rect.center(),
                            Align2::CENTER_CENTER,
                            badge_txt,
                            theme::font_semibold(8.5),
                            badge_fg,
                        );

                        let btn_y = y0 + 23.0;
                        let btn_size = Vec2::splat(17.0);
                        let mut bx = full_header_rect.left() + 15.0;

                        let pill_rect_m = Rect::from_min_size(Pos2::new(bx, btn_y), btn_size)
                            .intersect(tracks_viewport_rect);
                        if pill_rect_m.height() >= 4.0
                            && mini_header_pill(
                                ui,
                                pill_rect_m,
                                ui.id().with(("m_btn", track.id)),
                                "M",
                                track.muted,
                                Color32::from_rgb(245, 158, 11),
                            )
                            .clicked()
                        {
                            ui_state.checkpoint();
                            if let Some(t) = ui_state.project.find_track_mut(track.id) {
                                t.muted = !t.muted;
                            }
                            ui_state.project_changed();
                            actions.push(UiAction::ProjectChanged);
                        }
                        bx += 20.0;

                        let pill_rect_s = Rect::from_min_size(Pos2::new(bx, btn_y), btn_size)
                            .intersect(tracks_viewport_rect);
                        if pill_rect_s.height() >= 4.0
                            && mini_header_pill(
                                ui,
                                pill_rect_s,
                                ui.id().with(("s_btn", track.id)),
                                "S",
                                track.solo,
                                ACCENT_BLUE,
                            )
                            .clicked()
                        {
                            ui_state.checkpoint();
                            if let Some(t) = ui_state.project.find_track_mut(track.id) {
                                t.solo = !t.solo;
                            }
                            ui_state.project_changed();
                            actions.push(UiAction::ProjectChanged);
                        }
                        bx += 20.0;

                        let pill_rect_r = Rect::from_min_size(Pos2::new(bx, btn_y), btn_size)
                            .intersect(tracks_viewport_rect);
                        if pill_rect_r.height() >= 4.0
                            && mini_header_pill(
                                ui,
                                pill_rect_r,
                                ui.id().with(("r_btn", track.id)),
                                "R",
                                track.armed,
                                PLAYHEAD_RED,
                            )
                            .clicked()
                        {
                            ui_state.checkpoint();
                            if let Some(t) = ui_state.project.find_track_mut(track.id) {
                                t.armed = !t.armed;
                            }
                            ui_state.project_changed();
                            actions.push(UiAction::ProjectChanged);
                        }
                        bx += 20.0;

                        let pill_rect_i = Rect::from_min_size(Pos2::new(bx, btn_y), btn_size)
                            .intersect(tracks_viewport_rect);
                        if pill_rect_i.height() >= 4.0
                            && mini_header_pill(
                                ui,
                                pill_rect_i,
                                ui.id().with(("i_btn", track.id)),
                                "I",
                                track.monitor,
                                ACCENT_BLUE,
                            )
                            .clicked()
                        {
                            ui_state.checkpoint();
                            if let Some(t) = ui_state.project.find_track_mut(track.id) {
                                t.monitor = !t.monitor;
                            }
                            ui_state.project_changed();
                            actions.push(UiAction::ProjectChanged);
                        }
                        bx += 20.0;

                        let pill_rect_a = Rect::from_min_size(Pos2::new(bx, btn_y), btn_size)
                            .intersect(tracks_viewport_rect);
                        let auto_open = active_auto_lane.is_some();
                        let has_auto_data = track.automation.iter().any(|l| !l.points.is_empty());
                        if pill_rect_a.height() >= 4.0 {
                            let a_resp = mini_header_pill(
                                ui,
                                pill_rect_a,
                                ui.id().with(("a_btn", track.id)),
                                "A",
                                auto_open,
                                ACCENT_BLUE,
                            );
                            if !auto_open && has_auto_data {
                                pt_vp.circle_filled(
                                    Pos2::new(pill_rect_a.right() - 3.0, pill_rect_a.top() + 3.0),
                                    2.0,
                                    ACCENT_AMBER,
                                );
                            }
                            let a_clicked = a_resp
                                .on_hover_text("Toggle parameter automation lane")
                                .clicked();
                            if a_clicked {
                                ui_state.checkpoint();
                                if let Some(t) = ui_state.project.find_track_mut(track.id) {
                                    if t.automation.iter().any(|l| l.visible) {
                                        for lane in &mut t.automation {
                                            lane.visible = false;
                                        }
                                    } else if let Some(first) = t.automation.first_mut() {
                                        first.visible = true;
                                    } else {
                                        t.automation.push(
                                            crate::automation::AutomationLane::new(
                                                crate::automation::AutomationTarget::Volume,
                                            ),
                                        );
                                    }
                                }
                                ui_state.project_changed();
                                actions.push(UiAction::ProjectChanged);
                            }
                        }
                        bx += 22.0;

                        let sub_txt = if track.kind == TrackKind::Midi {
                            track
                                .instrument_name()
                                .map(|s| s.to_string())
                                .unwrap_or_else(|| "Empty".to_string())
                        } else {
                            format!("{} clips", track.clips.len())
                        };
                        let (tr_l, tr_r, tr_has_meter) = super::mixing::mixer_channel_meter(
                            crate::routing::MixerNode::Track(track.id),
                            &ui_state.project,
                            audio,
                        );
                        let sub_right_pad = if tr_has_meter { 16.0 } else { 6.0 };
                        let sub_clip = Rect::from_min_max(
                            Pos2::new(bx, btn_y),
                            Pos2::new(full_header_rect.right() - sub_right_pad, clip_y1 - 2.0),
                        );
                        pt_vp.with_clip_rect(sub_clip).text(
                            Pos2::new(bx, btn_y + 8.5),
                            Align2::LEFT_CENTER,
                            sub_txt,
                            theme::font_regular(10.0),
                            TEXT_MUTED,
                        );

                        if tr_has_meter && vis_clip_y1 > btn_y + 6.0 {
                            let m_top = btn_y.max(vis_y0 + 1.0);
                            let m_bot = (clip_y1 - 4.0).min(vis_y1 - 2.0);
                            let m_span = (m_bot - m_top).max(4.0);
                            let m_x = full_header_rect.right() - 12.0;
                            for (ch, pk) in [tr_l, tr_r].into_iter().enumerate() {
                                let ch_x = m_x + ch as f32 * 4.0;
                                let slot_r = Rect::from_min_max(
                                    Pos2::new(ch_x, m_top),
                                    Pos2::new(ch_x + 2.5, m_bot),
                                );
                                pt_vp.rect_filled(slot_r, CornerRadius::same(1), SURFACE_SUBTLE);
                                let h = pk.clamp(0.0, 1.0) * m_span;
                                if h > 0.5 {
                                    let col = if pk > 0.9 {
                                        PLAYHEAD_RED
                                    } else if pk > 0.72 {
                                        ACCENT_AMBER
                                    } else {
                                        crate::theme::ACCENT_GREEN
                                    };
                                    pt_vp.rect_filled(
                                        Rect::from_min_max(
                                            Pos2::new(ch_x, m_bot - h),
                                            Pos2::new(ch_x + 2.5, m_bot),
                                        ),
                                        CornerRadius::same(1),
                                        col,
                                    );
                                }
                            }
                        }

                        if hdr_resp.clicked() {
                            ui_state.select_track(track.id);
                        }
                        if hdr_resp.double_clicked() && track.kind == TrackKind::Midi {
                            ui_state.prepare_instrument_track(track.id);
                        }

                        // ── Track Timeline Lane ──
                        let lane_resp = ui.interact(
                            vis_lane_rect,
                            ui.id().with(("arr_lane", track.id)),
                            Sense::click(),
                        );

                        // Draw & interact with each clip (unified left/right edge resize + body move)
                        let frozen_ids = ui_state.frozen_clips_for_track(track);
                        let mut any_clip_hovered = false;
                        for clip in &track.clips {
                            let cx0 = beat_to_x(clip.start_beat);
                            let cx1 = beat_to_x(clip.end_beat());
                            if cx1 < timeline_left || cx0 > timeline_right {
                                continue;
                            }
                            // Clip the drawing to the viewport after mapping its full beat range.
                            let full_crect = Rect::from_min_max(
                                Pos2::new(cx0, y0 + 3.0),
                                Pos2::new(cx1.max(cx0 + 6.0), clip_y1 - 4.0),
                            );
                            let vis_crect = full_crect.intersect(tracks_tl_rect);
                            if vis_crect.height() < 4.0 || vis_crect.width() < 4.0 {
                                continue;
                            }
                            if context_click.is_some_and(|pos| vis_crect.contains(pos)) {
                                menu_target = Some(TrackMenuTarget::Clip { track: track.id, clip: clip.id });
                            }
                            let selected = ui_state.selected_clip == Some(clip.id);
                            widgets::draw_clip_card(
                                &pt_tl,
                                full_crect,
                                clip,
                                ui_state.project.bpm,
                                &clip_timeline,
                                selected,
                                track.kind == TrackKind::Idea,
                            );
                            let frozen = frozen_ids.as_ref().is_some_and(|ids| ids.contains(&clip.id));
                            if frozen {
                                pt_tl.rect_stroke(
                                    full_crect,
                                    CornerRadius::same(6),
                                    Stroke::new(1.0_f32, ACCENT_BLUE),
                                    StrokeKind::Inside,
                                );
                                if vis_crect.width() >= 26.0 && vis_crect.height() >= 18.0 {
                                    let badge = Rect::from_min_size(
                                        Pos2::new(vis_crect.right() - 20.0, vis_crect.top() + 3.0),
                                        Vec2::new(16.0, 14.0),
                                    );
                                    pt_tl.rect_filled(badge, CornerRadius::same(4), ACCENT_BLUE_SOFT);
                                    pt_tl.rect_stroke(
                                        badge,
                                        CornerRadius::same(4),
                                        Stroke::new(1.0_f32, ACCENT_BLUE_BORDER),
                                        StrokeKind::Inside,
                                    );
                                    pt_tl.text(
                                        badge.center(),
                                        Align2::CENTER_CENTER,
                                        icons::SNOWFLAKE,
                                        egui::FontId::proportional(9.5),
                                        ACCENT_BLUE,
                                    );
                                }
                            }

                            let clip_resp = ui.interact(
                                vis_crect,
                                ui.id().with(("clip_body", clip.id)),
                                Sense::click_and_drag(),
                            );
                            if clip_resp.hovered() {
                                any_clip_hovered = true;
                            }

                            let edge_w = (vis_crect.width() * 0.30).clamp(8.0, 14.0);
                            let left_edge_vis = cx0 >= timeline_left - 2.0;
                            let right_edge_vis = cx1 <= timeline_right + 2.0;
                            let hover_pos =
                                pointer_pos.filter(|pt| vis_crect.expand2(Vec2::new(4.0, 0.0)).contains(*pt));
                            let near_right = right_edge_vis
                                && hover_pos.is_some_and(|pt| (vis_crect.right() - pt.x).abs() <= edge_w);
                            let near_left = !near_right
                                && left_edge_vis
                                && hover_pos.is_some_and(|pt| (pt.x - vis_crect.left()).abs() <= edge_w);

                            if !clip.locked && (pointer_tool || near_left || near_right) && clip_resp.hovered() && (near_left || near_right)
                            {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                                let ex = if near_left {
                                    vis_crect.left() + 1.5
                                } else {
                                    vis_crect.right() - 1.5
                                };
                                pt_tl.line_segment(
                                    [Pos2::new(ex, vis_crect.top() + 3.0), Pos2::new(ex, vis_crect.bottom() - 3.0)],
                                    Stroke::new(2.2_f32, ACCENT_BLUE),
                                );
                            }

                            if clip_resp.drag_started_by(egui::PointerButton::Primary) && !clip.locked {
                                ui_state.select_clip(clip.id);
                                ui_state.checkpoint();
                                let press_in_clip = press_pos
                                    .filter(|pt| vis_crect.expand2(Vec2::new(6.0, 3.0)).contains(*pt));
                                let drag_near_right = right_edge_vis
                                    && press_in_clip
                                        .is_some_and(|pt| (vis_crect.right() - pt.x).abs() <= edge_w);
                                let drag_near_left = !drag_near_right
                                    && left_edge_vis
                                    && press_in_clip
                                        .is_some_and(|pt| (pt.x - vis_crect.left()).abs() <= edge_w);
                                if drag_near_right {
                                    active_drag = Some(TimelineDragKind::ClipResizeRight {
                                        clip_id: clip.id,
                                        anchor_start: clip.start_beat,
                                    });
                                } else if drag_near_left {
                                    active_drag = Some(TimelineDragKind::ClipResizeLeft {
                                        clip_id: clip.id,
                                        anchor_end: clip.end_beat(),
                                    });
                                } else {
                                    let grab_beat = clip_resp
                                        .interact_pointer_pos()
                                        .map(|pt| x_to_beat(pt.x))
                                        .unwrap_or(clip.start_beat);
                                    active_drag = Some(TimelineDragKind::ClipMove {
                                        clip_id: clip.id,
                                        track_id: track.id,
                                        grab_offset_beats: (grab_beat - clip.start_beat).max(0.0),
                                    });
                                }
                            }

                            if clip_resp.clicked() {
                                ui_state.select_clip(clip.id);
                            }
                            if clip_resp.double_clicked() {
                                ui_state.select_clip(clip.id);
                                ui_state.bottom_tab = BottomTab::Clip;
                                ui_state.show_bottom_dock = true;
                            }
                        }

                        if is_ideas && !any_clip_hovered && lane_resp.clicked() {
                            ui_state.select_track(track.id);
                        } else if !is_ideas && lane_resp.double_clicked() && !any_clip_hovered {
                            let click_beat = lane_resp
                                .interact_pointer_pos()
                                .map(|pt| x_to_beat(pt.x))
                                .unwrap_or(audio.position_beats);
                            let bar_start = ((click_beat / bpb).floor().max(0.0)) * bpb;
                            create_empty_midi_clip_at(ui_state, Some(track.id), bar_start, bpb, actions);
                        } else if lane_resp.clicked() && !any_clip_hovered {
                            if ui_state.timeline_tool == TimelineTool::Pencil {
                                let click_beat = lane_resp
                                    .interact_pointer_pos()
                                    .map(|pt| x_to_beat(pt.x))
                                    .unwrap_or(audio.position_beats);
                                let snapped =
                                    snap_floor(click_beat, ui_state.snap_enabled, ui_state.snap_beats);
                                create_empty_midi_clip_at(
                                    ui_state,
                                    Some(track.id),
                                    snapped,
                                    bpb,
                                    actions,
                                );
                            } else {
                                ui_state.select_track(track.id);
                            }
                        }

                        if let Some(active_lane) = &active_auto_lane {
                            let auto_ctx = AutoSubLaneCtx {
                                track_id: track.id,
                                header_left: grid_rect.left(),
                                timeline_left,
                                timeline_right,
                                clip_y1,
                                row_bottom: y1,
                                viewport_rect: tracks_viewport_rect,
                                timeline_rect: tracks_tl_rect,
                                ppb,
                                scroll_beats: ui_state.timeline_scroll_beats,
                                snap_on,
                                snap_beats: ui_state.snap_beats,
                            };
                            draw_track_automation_row(
                                ui_state,
                                ui,
                                &pt_vp,
                                &pt_tl,
                                audio,
                                &auto_ctx,
                                active_lane,
                                &mut active_drag,
                                actions,
                            );
                        }

                        // Track bottom-edge vertical resize seam (expands/shrinks individual MIDI or Audio tracks)
                        if y1 >= tracks_viewport_rect.top() + 6.0
                            && y1 <= tracks_viewport_rect.bottom() + 2.0
                        {
                            let seam_rect = Rect::from_min_max(
                                Pos2::new(grid_rect.left(), (y1 - 3.0).max(tracks_viewport_rect.top())),
                                Pos2::new(timeline_right, (y1 + 3.0).min(tracks_viewport_rect.bottom())),
                            );
                            let seam_resp = ui
                                .interact(
                                    seam_rect,
                                    ui.id().with(("arr_track_resize", track.id)),
                                    Sense::click_and_drag(),
                                )
                                .on_hover_text("Drag to resize track height (double-click to reset)");
                            if seam_resp.hovered()
                                || active_track_resize
                                    .is_some_and(|r| r.track_id == track.id)
                            {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
                                pt_vp.line_segment(
                                    [Pos2::new(grid_rect.left(), y1), Pos2::new(timeline_right, y1)],
                                    Stroke::new(2.0_f32, ACCENT_BLUE),
                                );
                            }
                            if seam_resp.drag_started_by(egui::PointerButton::Primary)
                                && let Some(pt) = pointer_pos {
                                    active_track_resize = Some(TrackResizeDrag {
                                        track_id: track.id,
                                        start_h: clip_h,
                                        start_y: pt.y,
                                    });
                                }
                            if seam_resp.double_clicked() {
                                track_heights.insert(track.id, default_track_h);
                            }
                        }
                    }

                    show_track_context_menu(ui_state, ui, &visible_tracks, menu_target, audio.position_beats, actions);

                    // Bottom border after last visible track inside tracks viewport
                    if cur_y >= tracks_viewport_rect.top() && cur_y <= tracks_viewport_rect.bottom() {
                        pt_vp.line_segment(
                            [Pos2::new(grid_rect.left(), cur_y), Pos2::new(timeline_right, cur_y)],
                            Stroke::new(1.0_f32, BORDER_SUBTLE),
                        );
                    }

                    // Highlight drop target when dragging an instrument or effect from the left sidebar
                    if let Some(payload) = super::get_library_drag(ui.ctx())
                        && let Some(pt) = pointer_pos.filter(|p| tracks_viewport_rect.contains(*p)) {
                            if let Some((tid, y0, y1)) = row_bounds
                                .iter()
                                .find(|(_, y0, y1)| pt.y >= *y0 && pt.y < *y1)
                                .copied()
                            {
                                let drop_rect = Rect::from_min_max(
                                    Pos2::new(grid_rect.left(), y0.max(tracks_viewport_rect.top())),
                                    Pos2::new(timeline_right, y1.min(tracks_viewport_rect.bottom())),
                                );
                                if drop_rect.height() > 2.0 {
                                    pt_vp.rect_filled(
                                        drop_rect,
                                        0.0,
                                        ACCENT_BLUE.gamma_multiply(0.10),
                                    );
                                    pt_vp.rect_stroke(
                                        drop_rect,
                                        0.0,
                                        Stroke::new(2.0_f32, ACCENT_BLUE),
                                        StrokeKind::Inside,
                                    );
                                }
                                if !ui.input(|i| i.pointer.primary_down()) {
                                    super::apply_library_payload_to_track(
                                        ui_state, tid, payload, actions,
                                    );
                                    super::clear_library_drag(ui.ctx());
                                }
                            } else if payload.is_instrument() {
                                let drop_y0 = cur_y.max(tracks_viewport_rect.top());
                                if tracks_viewport_rect.bottom() > drop_y0 + 16.0 {
                                    let drop_rect = Rect::from_min_max(
                                        Pos2::new(grid_rect.left(), drop_y0),
                                        Pos2::new(timeline_right, tracks_viewport_rect.bottom()),
                                    );
                                    pt_vp.rect_filled(
                                        drop_rect,
                                        0.0,
                                        ACCENT_BLUE.gamma_multiply(0.08),
                                    );
                                    pt_vp.rect_stroke(
                                        drop_rect,
                                        0.0,
                                        Stroke::new(1.5_f32, ACCENT_BLUE),
                                        StrokeKind::Inside,
                                    );
                                    pt_vp.text(
                                        drop_rect.center(),
                                        Align2::CENTER_CENTER,
                                        format!("Drop to create new track with {}", payload.label()),
                                        theme::font_semibold(12.0),
                                        ACCENT_BLUE,
                                    );
                                    if !ui.input(|i| i.pointer.primary_down()) {
                                        super::apply_library_payload_to_new_track(
                                            ui_state, payload, actions,
                                        );
                                        super::clear_library_drag(ui.ctx());
                                    }
                                }
                            }
                        }
                },
            );

            // Process active track height resize drag
            if let Some(tr) = active_track_resize {
                if ui.input(|i| i.pointer.primary_down()) {
                    if let Some(pt) = pointer_pos {
                        let new_h = (tr.start_h + (pt.y - tr.start_y)).clamp(min_track_h, max_track_h);
                        track_heights.insert(tr.track_id, new_h);
                    }
                } else {
                    active_track_resize = None;
                }
            }
            ui.data_mut(|d| {
                d.insert_temp(heights_store_id, track_heights);
                d.insert_temp(resize_track_store, active_track_resize);
            });

            // Process active timeline move / resize drag (clips, sections, harmony blocks)
            if let Some(drag) = active_drag.clone() {
                if ui.input(|i| i.pointer.primary_down()) {
                    match drag {
                        TimelineDragKind::ClipMove { .. }
                        | TimelineDragKind::SectionMove { .. }
                        | TimelineDragKind::HarmonyMove { .. }
                        | TimelineDragKind::TempoPointDrag { .. }
                        | TimelineDragKind::AutomationPointDrag { .. } => {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                        }
                        TimelineDragKind::ClipResizeLeft { .. }
                        | TimelineDragKind::ClipResizeRight { .. }
                        | TimelineDragKind::SectionResizeLeft { .. }
                        | TimelineDragKind::SectionResizeRight { .. }
                        | TimelineDragKind::HarmonyResizeLeft { .. }
                        | TimelineDragKind::HarmonyResizeRight { .. } => {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                        }
                    }
                    if let Some(pt) = pointer_pos {
                        let raw_beat = x_to_beat(pt.x);
                        match drag {
                            TimelineDragKind::ClipMove {
                                clip_id,
                                track_id,
                                grab_offset_beats,
                            } => {
                                let new_start = snap_round(
                                    (raw_beat - grab_offset_beats).max(0.0),
                                    snap_on,
                                    ui_state.snap_beats,
                                );
                                let target_track = row_bounds
                                    .iter()
                                    .find(|(_, ty0, ty1)| pt.y >= *ty0 && pt.y < *ty1)
                                    .map(|(tid, _, _)| *tid)
                                    .unwrap_or(track_id);
                                if ui_state
                                    .project
                                    .move_clip(clip_id, target_track, new_start)
                                    .is_ok()
                                {
                                    ui_state.selected_track = Some(target_track);
                                    ui_state.project_changed();
                                    actions.push(UiAction::ProjectChanged);
                                }
                            }
                            TimelineDragKind::ClipResizeRight {
                                clip_id,
                                anchor_start,
                            } => {
                                let end_b = snap_round(
                                    raw_beat.max(anchor_start + 0.25),
                                    snap_on,
                                    ui_state.snap_beats,
                                );
                                let len = (end_b - anchor_start).max(0.25);
                                if ui_state
                                    .project
                                    .trim_clip(clip_id, anchor_start, len)
                                    .is_ok()
                                {
                                    ui_state.project_changed();
                                    actions.push(UiAction::ProjectChanged);
                                }
                            }
                            TimelineDragKind::ClipResizeLeft {
                                clip_id,
                                anchor_end,
                            } => {
                                let max_start = (anchor_end - 0.25).max(0.0);
                                let new_start = snap_round(raw_beat, snap_on, ui_state.snap_beats)
                                    .clamp(0.0, max_start);
                                let new_len = (anchor_end - new_start).max(0.25);
                                if resize_clip_left_edge(&mut ui_state.project, clip_id, new_start, new_len) {
                                    ui_state.project_changed();
                                    actions.push(UiAction::ProjectChanged);
                                }
                            }
                            TimelineDragKind::SectionMove {
                                sec_id,
                                grab_offset_beats,
                            } => {
                                let new_start = snap_round(
                                    (raw_beat - grab_offset_beats).max(0.0),
                                    snap_on,
                                    ui_state.snap_beats,
                                );
                                let old_start = ui_state
                                    .project
                                    .sections
                                    .iter()
                                    .find(|s| s.id == sec_id && !s.locked)
                                    .map(|s| s.start_beat);
                                if let Some(prev_start) = old_start {
                                    if let Some(s) =
                                        ui_state.project.sections.iter_mut().find(|s| s.id == sec_id)
                                    {
                                        s.start_beat = new_start;
                                    }
                                    shift_project_section_automation(
                                        &mut ui_state.project,
                                        sec_id,
                                        new_start - prev_start,
                                    );
                                    ui_state.project_changed();
                                    actions.push(UiAction::ProjectChanged);
                                }
                            }
                            TimelineDragKind::SectionResizeRight {
                                sec_id,
                                anchor_start,
                            } => {
                                let end_b = snap_round(
                                    raw_beat.max(anchor_start + 0.5),
                                    snap_on,
                                    ui_state.snap_beats,
                                );
                                let len = (end_b - anchor_start).max(0.5);
                                let old = ui_state
                                    .project
                                    .sections
                                    .iter()
                                    .find(|s| s.id == sec_id && !s.locked)
                                    .map(|s| (s.start_beat, s.length_beats));
                                if let Some((old_start, old_len)) = old {
                                    if let Some(s) =
                                        ui_state.project.sections.iter_mut().find(|s| s.id == sec_id)
                                    {
                                        s.length_beats = len;
                                    }
                                    scale_project_section_automation(
                                        &mut ui_state.project,
                                        sec_id,
                                        old_start,
                                        old_len,
                                        old_start,
                                        len,
                                    );
                                    ui_state.project_changed();
                                    actions.push(UiAction::ProjectChanged);
                                }
                            }
                            TimelineDragKind::SectionResizeLeft { sec_id, anchor_end } => {
                                let max_start = (anchor_end - 0.5).max(0.0);
                                let new_start = snap_round(raw_beat, snap_on, ui_state.snap_beats)
                                    .clamp(0.0, max_start);
                                let new_len = (anchor_end - new_start).max(0.5);
                                let old = ui_state
                                    .project
                                    .sections
                                    .iter()
                                    .find(|s| s.id == sec_id && !s.locked)
                                    .map(|s| (s.start_beat, s.length_beats));
                                if let Some((old_start, old_len)) = old {
                                    if let Some(s) =
                                        ui_state.project.sections.iter_mut().find(|s| s.id == sec_id)
                                    {
                                        s.start_beat = new_start;
                                        s.length_beats = new_len;
                                    }
                                    scale_project_section_automation(
                                        &mut ui_state.project,
                                        sec_id,
                                        old_start,
                                        old_len,
                                        new_start,
                                        new_len,
                                    );
                                    ui_state.project_changed();
                                    actions.push(UiAction::ProjectChanged);
                                }
                            }
                            TimelineDragKind::HarmonyMove {
                                ev_id,
                                grab_offset_beats,
                            } => {
                                let new_start = snap_round(
                                    (raw_beat - grab_offset_beats).max(0.0),
                                    snap_on,
                                    ui_state.snap_beats,
                                );
                                if let Some(e) = ui_state.project.harmony.iter_mut().find(|e| e.id == ev_id)
                                    && !e.locked {
                                        e.start_beat = new_start;
                                        ui_state.project_changed();
                                        actions.push(UiAction::ProjectChanged);
                                    }
                            }
                            TimelineDragKind::HarmonyResizeRight { ev_id, anchor_start } => {
                                let end_b = snap_round(
                                    raw_beat.max(anchor_start + 0.25),
                                    snap_on,
                                    ui_state.snap_beats,
                                );
                                let len = (end_b - anchor_start).max(0.25);
                                if let Some(e) = ui_state.project.harmony.iter_mut().find(|e| e.id == ev_id)
                                    && !e.locked {
                                        e.length_beats = len;
                                        ui_state.project_changed();
                                        actions.push(UiAction::ProjectChanged);
                                    }
                            }
                            TimelineDragKind::HarmonyResizeLeft { ev_id, anchor_end } => {
                                let max_start = (anchor_end - 0.25).max(0.0);
                                let new_start = snap_round(raw_beat, snap_on, ui_state.snap_beats)
                                    .clamp(0.0, max_start);
                                let new_len = (anchor_end - new_start).max(0.25);
                                if let Some(e) = ui_state.project.harmony.iter_mut().find(|e| e.id == ev_id)
                                    && !e.locked {
                                        e.start_beat = new_start;
                                        e.length_beats = new_len;
                                        ui_state.project_changed();
                                        actions.push(UiAction::ProjectChanged);
                                    }
                            }
                            TimelineDragKind::TempoPointDrag { point_id } => {
                                if tempo_h > 0.0 {
                                    let y_top = tempo_top + 5.0;
                                    let y_bot = tracks_top - 5.0;
                                    let y_span = (y_bot - y_top).max(1.0);
                                    let norm = ((y_bot - pt.y) / y_span).clamp(0.0, 1.0) as f64;
                                    let new_bpm = (((40.0 + norm * 200.0) * 2.0).round() / 2.0)
                                        .clamp(crate::tempo::MIN_BPM, crate::tempo::MAX_BPM);
                                    let mut target_beat =
                                        snap_round(raw_beat, snap_on, ui_state.snap_beats).max(0.0);
                                    let other_beats: Vec<f64> = ui_state
                                        .project
                                        .tempo_map
                                        .iter()
                                        .filter(|p| p.id != point_id)
                                        .map(|p| p.beat)
                                        .collect();
                                    while other_beats.iter().any(|b| (*b - target_beat).abs() < 0.05) {
                                        target_beat += 0.0625;
                                    }
                                    edit_tempo_lane(ui_state, actions, |points| {
                                        if let Some(pt) =
                                            points.iter_mut().find(|p| p.id == point_id)
                                        {
                                            pt.beat = target_beat;
                                            pt.bpm = new_bpm;
                                        }
                                    });
                                }
                            }
                            TimelineDragKind::AutomationPointDrag {
                                track_id,
                                lane_id,
                                point_id,
                                y_top,
                                y_bot,
                            } => {
                                let y_span = (y_bot - y_top).max(1.0);
                                let norm = ((y_bot - pt.y) / y_span).clamp(0.0, 1.0);
                                let mut target_beat =
                                    snap_round(raw_beat, snap_on, ui_state.snap_beats).max(0.0);
                                if let Some(track) = ui_state.project.find_track_mut(track_id)
                                    && let Some(lane) =
                                        track.automation.iter_mut().find(|l| l.id == lane_id)
                                {
                                    while lane.points.iter().any(|p| {
                                        p.id != point_id && (p.beat - target_beat).abs() < 0.01
                                    }) {
                                        target_beat += 0.0625;
                                    }
                                    let new_val = lane.target.denormalize(norm);
                                    if let Some(point) =
                                        lane.points.iter_mut().find(|p| p.id == point_id)
                                    {
                                        point.beat = target_beat;
                                        point.value = new_val;
                                    }
                                    lane.sort_points();
                                    ui_state.project_changed();
                                    actions.push(UiAction::ProjectChanged);
                                }
                            }
                        }
                    }
                } else {
                    active_drag = None;
                }
            }
            ui.data_mut(|d| d.insert_temp(drag_state_store, active_drag));

            // ── Vertical Divider between Headers and Timeline ──
            p.line_segment(
                [Pos2::new(timeline_left, grid_rect.top()), Pos2::new(timeline_left, tracks_bot)],
                Stroke::new(1.0_f32, BORDER_STRONG),
            );
            p.line_segment(
                [Pos2::new(grid_rect.left(), tracks_bot), Pos2::new(grid_rect.right(), tracks_bot)],
                Stroke::new(1.0_f32, BORDER_SUBTLE),
            );

            // ── Track-only Vertical Scrollbar (right edge of tracks viewport) ──
            if max_vscroll > 0.0 && vscroll_w > 0.0 {
                let vsb_rect = Rect::from_min_max(
                    Pos2::new(timeline_right, tracks_top),
                    Pos2::new(grid_rect.right(), tracks_bot),
                );
                p.rect_filled(vsb_rect, 0.0, SURFACE_SUBTLE);
                let vsb_resp = ui.interact(vsb_rect, ui.id().with("arr_vscroll"), Sense::click_and_drag());
                let thumb_frac = (tracks_view_h / total_tracks_h.max(1.0)).clamp(0.1, 1.0);
                let thumb_h = (vsb_rect.height() * thumb_frac).max(28.0);
                let vfrac = (vscroll_y / max_vscroll).clamp(0.0, 1.0);
                let thumb_y = vsb_rect.top() + (vsb_rect.height() - thumb_h) * vfrac;
                let thumb_rect = Rect::from_min_size(
                    Pos2::new(vsb_rect.left() + 2.0, thumb_y),
                    Vec2::new((vsb_rect.width() - 4.0).max(4.0), thumb_h),
                );
                p.rect_filled(
                    thumb_rect,
                    CornerRadius::same(3),
                    if vsb_resp.hovered() || vsb_resp.dragged() {
                        TEXT_MUTED
                    } else {
                        BORDER_STRONG
                    },
                );
                if (vsb_resp.clicked() || vsb_resp.dragged())
                    && let Some(pt) = vsb_resp.interact_pointer_pos() {
                        let frac = ((pt.y - vsb_rect.top() - thumb_h * 0.5)
                            / (vsb_rect.height() - thumb_h).max(1.0))
                            .clamp(0.0, 1.0);
                        vscroll_y = frac * max_vscroll;
                    }
            }
            ui.data_mut(|d| d.insert_temp(vscroll_store_id, vscroll_y));

            // ── Continuous Unbroken Red Playhead Line (Top of ruler to bottom of tracks viewport) ──
            let ph_x = beat_to_x(playhead_beat);
            if ph_x >= timeline_left - 2.0 && ph_x <= timeline_right + 2.0 {
                let clamped_ph_x = ph_x.clamp(timeline_left, timeline_right);
                let p_timeline = p.with_clip_rect(timeline_rect);
                p_timeline.line_segment(
                    [
                        Pos2::new(clamped_ph_x, grid_rect.top()),
                        Pos2::new(clamped_ph_x, tracks_bot),
                    ],
                    Stroke::new(if is_scrubbing { 2.2_f32 } else { 1.6_f32 }, PLAYHEAD_RED),
                );
                p_timeline.circle_filled(
                    Pos2::new(clamped_ph_x, grid_rect.top() + 5.0),
                    5.0,
                    PLAYHEAD_RED,
                );
            }

            // ── Bottom Slim Horizontal Timeline Scrollbar ──
            p.rect_filled(scrollbar, 0.0, SURFACE_SUBTLE);
            let thumb_rect = Rect::from_min_size(
                Pos2::new(thumb_left(ui_state.timeline_scroll_beats), scrollbar.top() + 2.0),
                Vec2::new(thumb_w, scrollbar.height() - 4.0),
            );
            p.rect_filled(
                thumb_rect,
                CornerRadius::same(3),
                if sb_resp.hovered() || sb_resp.dragged() {
                    TEXT_MUTED
                } else {
                    BORDER_STRONG
                },
            );
        });
}

fn resize_clip_left_edge(
    project: &mut crate::model::Project,
    clip_id: Uuid,
    new_start: f64,
    new_len: f64,
) -> bool {
    if project.trim_clip(clip_id, new_start, new_len).is_ok() {
        return true;
    }
    let Some(clip) = project.find_clip_mut(clip_id) else {
        return false;
    };
    if clip.locked {
        return false;
    }
    if let crate::model::ClipContent::Midi { notes } = &mut clip.content {
        let delta = new_start - clip.start_beat;
        let offset = clip.source_offset_beats + delta;
        let shift = if offset < 0.0 {
            let needed = -offset;
            clip.source_offset_beats = 0.0;
            needed
        } else {
            clip.source_offset_beats = offset;
            0.0
        };
        if shift > 0.0 {
            for note in notes.iter_mut() {
                note.start_beat += shift;
            }
        }
        clip.start_beat = new_start;
        clip.length_beats = new_len;
        return true;
    }
    false
}

fn show_track_context_menu(
    ui_state: &mut DawUi,
    ui: &egui::Ui,
    visible_tracks: &[(usize, Track)],
    clicked: Option<TrackMenuTarget>,
    playhead_beat: f64,
    actions: &mut Vec<UiAction>,
) {
    let id = ui.make_persistent_id(("track_context_menu", ui_state.project.id, ui_state.is_ideas_workspace()));
    let target = if let Some(target) = clicked {
        ui.data_mut(|d| d.insert_temp(id, target));
        match target {
            TrackMenuTarget::Header(track) | TrackMenuTarget::Lane { track, .. } => {
                ui_state.select_track(track);
                ui_state.selected_clip = None;
                ui_state.selected_note_indices.clear();
            }
            TrackMenuTarget::Clip { track, clip } => {
                if ui_state.selected_clip != Some(clip) {
                    ui_state.selected_note_indices.clear();
                }
                ui_state.select_track(track);
                ui_state.selected_clip = Some(clip);
            }
            TrackMenuTarget::Background { .. } => {}
        }
        target
    } else if egui::Popup::is_id_open(ui.ctx(), id) {
        let Some(target) = ui.data(|d| d.get_temp(id)) else { return };
        target
    } else {
        return;
    };
    let popup = track_popup(ui, id, clicked.is_some());
    let bpb = ui_state.project.beats_per_bar().max(0.25);
    let find_track = |id| visible_tracks.iter().map(|(_, track)| track).find(|t| t.id == id);
    match target {
        TrackMenuTarget::Header(id) => {
            if let Some(track) = find_track(id) {
                track_header_context_menu(ui_state, popup, track, bpb, playhead_beat, actions);
            }
        }
        TrackMenuTarget::Lane { track, bar_start } => {
            if let Some(track) = find_track(track) {
                lane_context_menu(ui_state, popup, track, bar_start, bpb, actions);
            }
        }
        TrackMenuTarget::Clip { track, clip } => {
            if let Some(track) = find_track(track)
                && let Some(clip) = track.clips.iter().find(|c| c.id == clip)
            {
                let frozen = ui_state.frozen_clips_for_track(track).is_some_and(|ids| ids.contains(&clip.id));
                clip_context_menu(ui_state, popup, track, clip, frozen, playhead_beat, actions);
            }
        }
        TrackMenuTarget::Background { bar_start } => {
            popup.show(|ui| {
                add_track_menu_items(ui_state, ui, actions);
                if let Some(bar_start) = bar_start {
                    ui.separator();
                    if !ui_state.is_ideas_workspace() && ui.button("Create Empty MIDI Clip (1 Bar)").clicked() {
                        create_empty_midi_clip_at(ui_state, None, bar_start, bpb, actions);
                        ui.close();
                    }
                    if ui.button("Add Song Section Here").clicked() {
                        add_new_section(ui_state, bpb * 4.0, Some(bar_start), actions);
                        ui.close();
                    }
                }
            });
        }
    }
}

pub(super) fn track_popup(ui: &egui::Ui, id: egui::Id, clicked: bool) -> egui::Popup<'static> {
    let popup = egui::Popup::menu(&ui.response())
        .id(id)
        .at_pointer_fixed()
        .open_memory(clicked.then_some(true.into()));
    if clicked {
        // Reopening outside the old menu replaces it on this same click.
        popup.close_behavior(egui::PopupCloseBehavior::IgnoreClicks)
    } else {
        popup
    }
}

fn add_track_menu_items(ui_state: &mut DawUi, ui: &mut egui::Ui, actions: &mut Vec<UiAction>) {
    for (label, kind) in [
        ("Add New MIDI Track", TrackKind::Midi),
        ("Add New Audio Track", TrackKind::Audio),
        ("Add New Idea Track", TrackKind::Idea),
    ] {
        if ui_state.is_ideas_workspace() && kind != TrackKind::Idea {
            continue;
        }
        if ui.button(label).clicked() {
            ui_state.checkpoint();
            let id = ui_state.project.add_track(kind);
            ui_state.select_track(id);
            ui_state.reveal_selected_track();
            ui_state.project_changed();
            actions.push(UiAction::ProjectChanged);
            ui.close();
        }
    }
}

pub(super) fn track_header_context_menu(
    ui_state: &mut DawUi,
    popup: egui::Popup<'_>,
    track: &Track,
    bpb: f64,
    playhead_beat: f64,
    actions: &mut Vec<UiAction>,
) {
    let tid = track.id;
    let bar_start = ((playhead_beat / bpb).floor().max(0.0)) * bpb;
    popup.show(|ui| {
        ui.set_min_width(195.0);
        ui.label(theme::text_semibold(&track.name, 11.5, TEXT_PRIMARY));
        ui.separator();
        if !ui_state.is_ideas_workspace() && ui.button("Add Empty MIDI Clip at Playhead").clicked() {
            create_empty_midi_clip_at(ui_state, Some(tid), bar_start, bpb, actions);
            ui.close();
        }
        if ui.button("Import Audio (WAV / MP3)...").clicked() {
            ui_state.select_track(tid);
            actions.push(UiAction::ImportAudio);
            ui.close();
        }
        if ui.button("Import MIDI (.mid)...").clicked() {
            ui_state.select_track(tid);
            actions.push(UiAction::ImportMidi);
            ui.close();
        }
        ui.separator();
        if track.kind == TrackKind::Midi && ui.button("Open Instrument").clicked() {
            ui_state.prepare_instrument_track(tid);
            ui.close();
        }
        if ui.button("Open Effects Rack").clicked() {
            ui_state.select_track(tid);
            ui_state.bottom_tab = BottomTab::Efek;
            ui_state.show_bottom_dock = true;
            ui.close();
        }
        if track.kind == TrackKind::Midi {
            if (track.render_cache.is_some() || !track.region_caches.is_empty())
                && ui.button("Unfreeze Track").clicked()
            {
                actions.push(UiAction::UnfreezeTrack { track: tid });
                ui.close();
            }
            if track.render_cache.is_none()
                && track.has_instrument()
                && ui.button("Freeze Track").clicked()
            {
                actions.push(UiAction::FreezeTrack { track: tid });
                ui.close();
            }
        }
        ui.separator();
        ui.menu_button("Add Track", |ui| add_track_menu_items(ui_state, ui, actions));
        if ui.button("Duplicate Track").clicked() {
            ui_state.checkpoint();
            let mut copy = track.clone();
            copy.id = Uuid::new_v4();
            copy.name = format!("{} Copy", copy.name);
            for c in &mut copy.clips {
                c.id = Uuid::new_v4();
            }
            let copy_id = copy.id;
            ui_state.project.tracks.push(copy);
            ui_state.select_track(copy_id);
            ui_state.project_changed();
            actions.push(UiAction::ProjectChanged);
            ui.close();
        }
        if ui.button("Clear All Clips").clicked() {
            ui_state.checkpoint();
            if let Some(t) = ui_state.project.find_track_mut(tid) {
                t.clips.retain(|c| c.locked);
            }
            ui_state.project_changed();
            actions.push(UiAction::ProjectChanged);
            ui.close();
        }
        if ui.button("Delete Track").clicked() {
            ui_state.checkpoint();
            ui_state.project.tracks.retain(|t| t.id != tid);
            if ui_state.selected_track == Some(tid) {
                ui_state.selected_track = None;
                ui_state.selected_mixer_node = None;
                ui_state.selected_clip = None;
                ui_state.selected_note_indices.clear();
                if let Some(next) = ui_state.project.tracks.first().map(|t| t.id) {
                    ui_state.select_track(next);
                }
            }
            let valid: std::collections::HashSet<Uuid> =
                ui_state.project.tracks.iter().map(|t| t.id).collect();
            ui_state.project.routing.prune_missing_tracks(&valid);
            ui_state.project_changed();
            actions.push(UiAction::ProjectChanged);
            ui.close();
        }
    });
}

fn lane_context_menu(
    ui_state: &mut DawUi,
    popup: egui::Popup<'_>,
    track: &Track,
    bar_start: f64,
    bpb: f64,
    actions: &mut Vec<UiAction>,
) {
    let tid = track.id;
    let bar_num = (bar_start / bpb).floor() as usize + 1;
    popup.show(|ui| {
        ui.set_min_width(210.0);
        ui.label(theme::text_semibold(
            format!("{} · Bar {}", track.name, bar_num),
            11.0,
            TEXT_MUTED,
        ));
        ui.separator();
        if ui.add_enabled(ui_state.clip_clipboard.is_some(), egui::Button::new("Paste Clip Here")).clicked() {
            ui_state.select_track(tid);
            super::paste_clip(ui_state, bar_start, actions);
            ui.close();
        }
        if !ui_state.is_ideas_workspace() {
            if ui.button("Create Empty MIDI Clip (1 Bar)").clicked() {
                create_empty_midi_clip_at(ui_state, Some(tid), bar_start, bpb, actions);
                ui.close();
            }
            if ui.button("Create Empty MIDI Clip (2 Bars)").clicked() {
                create_empty_midi_clip_at(ui_state, Some(tid), bar_start, bpb * 2.0, actions);
                ui.close();
            }
        }
        ui.separator();
        if ui.button("Import Audio (WAV / MP3) Here...").clicked() {
            ui_state.select_track(tid);
            actions.push(UiAction::ImportAudioAt { track: tid, beat: bar_start });
            ui.close();
        }
        if ui.button("Import MIDI Here...").clicked() {
            ui_state.select_track(tid);
            actions.push(UiAction::ImportMidiAt {
                track: (track.kind == TrackKind::Midi).then_some(tid),
                beat: bar_start,
            });
            ui.close();
        }
        ui.separator();
        if ui.button("Add Song Section Here").clicked() {
            add_new_section(ui_state, bpb * 4.0, Some(bar_start), actions);
            ui.close();
        }
        add_track_menu_items(ui_state, ui, actions);
        if !track.clips.is_empty() {
            ui.separator();
            if ui.button("Clear Unlocked Clips").clicked() {
                ui_state.checkpoint();
                if let Some(t) = ui_state.project.find_track_mut(tid) {
                    t.clips.retain(|c| c.locked);
                }
                ui_state.project_changed();
                actions.push(UiAction::ProjectChanged);
                ui.close();
            }
        }
    });
}

fn clip_context_menu(
    ui_state: &mut DawUi,
    popup: egui::Popup<'_>,
    track: &Track,
    clip: &Clip,
    clip_is_frozen: bool,
    playhead_beat: f64,
    actions: &mut Vec<UiAction>,
) {
    let cid = clip.id;
    let tid = track.id;
    popup.show(|ui| {
        let is_audio = matches!(clip.content, crate::model::ClipContent::Audio { .. });
        let is_locked = clip.locked;
        let has_clip_cache = track
            .region_caches
            .iter()
            .any(|rc| rc.kind == crate::model::RegionCacheKind::Clip && rc.region_id == cid);
        let can_freeze_clip = !is_audio
            && track.kind == TrackKind::Midi
            && track.has_instrument()
            && !clip.effective_notes().is_empty()
            && !clip_is_frozen;
        let clip_frozen_elsewhere = !has_clip_cache && clip_is_frozen;
        let clip_start_beat = clip.start_beat;
        let clip_end_beat = clip.end_beat();
        ui.set_min_width(195.0);
        ui.label(theme::text_semibold(&clip.name, 11.5, TEXT_PRIMARY));
        ui.separator();
        if ui.button("Open Clip Editor").clicked() {
            ui_state.select_clip(cid);
            ui_state.bottom_tab = BottomTab::Clip;
            ui_state.show_bottom_dock = true;
            ui.close();
        }
        let copy = ui.button("Copy Clip").clicked();
        let cut = ui.add_enabled(!is_locked, egui::Button::new("Cut Clip")).clicked();
        if copy || cut {
            super::copy_clip(ui_state, clip.clone());
            ui.ctx().copy_text(super::DAW_CLIPBOARD.to_owned());
            if cut {
                super::delete_clip(ui_state, cid, actions);
            }
            ui.close();
        }
        if ui.button("Duplicate Clip").clicked() {
            ui_state.checkpoint();
            if let Ok(new_id) = ui_state.project.duplicate_clip(cid) {
                ui_state.select_clip(new_id);
                ui_state.project_changed();
                actions.push(UiAction::ProjectChanged);
            }
            ui.close();
        }
        let can_split = playhead_beat > clip.start_beat + 0.05 && playhead_beat < clip.end_beat() - 0.05;
        if ui
            .add_enabled(can_split, egui::Button::new("Split at Playhead"))
            .clicked()
        {
            ui_state.checkpoint();
            if ui_state.project.split_clip(cid, playhead_beat).is_ok() {
                ui_state.project_changed();
                actions.push(UiAction::ProjectChanged);
            }
            ui.close();
        }
        if ui
            .button(if is_locked { "Unlock Clip" } else { "Lock Clip" })
            .clicked()
        {
            ui_state.checkpoint();
            if let Some(c) = ui_state.project.find_clip_mut(cid) {
                c.locked = !c.locked;
            }
            ui_state.project_changed();
            actions.push(UiAction::ProjectChanged);
            ui.close();
        }
        if has_clip_cache {
            if ui.button("Unfreeze Clip").clicked() {
                actions.push(UiAction::UnfreezeRegion {
                    track: tid,
                    region_id: cid,
                });
                ui.close();
            }
        } else if can_freeze_clip {
            if ui.button("Freeze Clip").clicked() {
                actions.push(UiAction::FreezeRegion {
                    track: tid,
                    kind: crate::model::RegionCacheKind::Clip,
                    region_id: cid,
                    start_beat: clip_start_beat,
                    end_beat: clip_end_beat,
                });
                ui.close();
            }
        } else if clip_frozen_elsewhere {
            ui.add_enabled(false, egui::Button::new("Frozen by Track/Section"));
        }
        if is_audio {
            ui.separator();
            if ui.button("Bounce Clip to Audio…").clicked() {
                actions.push(UiAction::BounceAudioClip { clip: cid });
                ui.close();
            }
            if ui.button("Detect Tempo & Downbeat…").clicked() {
                actions.push(UiAction::DetectTempo { clip: cid });
                ui.close();
            }
            if ui.add_enabled(!is_locked && !ui_state.tempo_fit_pending, egui::Button::new("Fit Audio to Tempo...")).clicked() {
                super::open_tempo_fit(ui_state, clip);
                ui.close();
            }
            if ui.add_enabled(ui_state.project.audio_crossfade_previous(cid).is_some(), egui::Button::new("Crossfade with Previous Clip"))
                .on_disabled_hover_text("Overlap two unlocked audio clips on this track")
                .clicked()
            {
                super::crossfade_clip(ui_state, cid, actions);
                ui.close();
            }
            if ui.button("AI Stem Separation...").clicked() {
                ui_state.separation_dialog.source_clip = Some(cid);
                ui_state.separation_dialog.open = true;
                ui.close();
            }
            if ui.button("Audio -> MIDI Transcription...").clicked() {
                ui_state.transcription_dialog.source_clip = Some(cid);
                ui_state.transcription_dialog.open = true;
                ui.close();
            }
        }
        if !is_locked {
            ui.separator();
            if ui.button("Delete Clip").clicked() {
                super::delete_clip(ui_state, cid, actions);
                ui.close();
            }
        }
    });
}

fn add_idea_track(ui_state: &mut DawUi, actions: &mut Vec<UiAction>) {
    ui_state.checkpoint();
    let id = ui_state.project.add_track(TrackKind::Idea);
    ui_state.select_track(id);
    ui_state.project_changed();
    actions.push(UiAction::ProjectChanged);
}

fn create_empty_midi_clip_at(
    ui_state: &mut DawUi,
    track_id: Option<Uuid>,
    start_beat: f64,
    length_beats: f64,
    actions: &mut Vec<UiAction>,
) {
    ui_state.checkpoint();
    let target_midi_id = match track_id.and_then(|id| ui_state.project.find_track(id).map(|t| (id, t.kind))) {
        Some((id, TrackKind::Midi)) => id,
        _ => ui_state.project.add_track(TrackKind::Midi),
    };
    let mut clip = Clip::midi("MIDI Clip", start_beat.max(0.0), length_beats.max(1.0), Vec::new());
    clip.name = "MIDI Clip".into();
    let cid = clip.id;
    if let Some(t) = ui_state.project.find_track_mut(target_midi_id) {
        t.clips.push(clip);
    }
    ui_state.select_track(target_midi_id);
    ui_state.select_clip(cid);
    ui_state.bottom_tab = BottomTab::Clip;
    ui_state.show_bottom_dock = true;
    ui_state.project_changed();
    actions.push(UiAction::ProjectChanged);
}

fn add_new_section(
    ui_state: &mut DawUi,
    length_beats: f64,
    at_beat: Option<f64>,
    actions: &mut Vec<UiAction>,
) {
    ui_state.checkpoint();
    let start = at_beat.unwrap_or_else(|| {
        ui_state
            .project
            .sections
            .iter()
            .map(|s| s.start_beat + s.length_beats)
            .fold(0.0_f64, f64::max)
    });
    let idx = ui_state.project.sections.len() + 1;
    let sec = SongSection::new(format!("Section {idx}"), start, length_beats.max(4.0));
    let id = sec.id;
    ui_state.project.sections.push(sec);
    ui_state.selected_section = Some(id);
    ui_state.project_changed();
    actions.push(UiAction::ProjectChanged);
}

fn mini_header_pill(
    ui: &mut egui::Ui,
    rect: Rect,
    id: egui::Id,
    label: &str,
    active: bool,
    active_bg: Color32,
) -> egui::Response {
    let resp = ui.interact(rect, id, Sense::click());
    let bg = if active {
        active_bg
    } else if resp.hovered() {
        SURFACE_MUTED
    } else {
        SURFACE_WHITE
    };
    let border = if active { active_bg } else { BORDER_SUBTLE };
    let fg = if active { Color32::WHITE } else { TEXT_SECONDARY };
    ui.painter().rect_filled(rect, CornerRadius::same(4), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0_f32, border),
        StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        theme::font_semibold(9.5),
        fg,
    );
    resp
}

fn tool_segment(ui: &mut egui::Ui, icon: &str, active: bool, tooltip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(24.0, 22.0), Sense::click());
    if active {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(5), ACCENT_BLUE_SOFT);
    } else if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(5), SURFACE_MUTED);
    }
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        icon,
        theme::font_regular(12.5),
        if active { ACCENT_BLUE } else { TEXT_SECONDARY },
    );
    resp.on_hover_text(tooltip)
}

fn toolbar_pill(ui: &mut egui::Ui, label: &str, active: bool) -> egui::Response {
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), theme::font_semibold(11.0), TEXT_PRIMARY);
    let w = (galley.size().x + 16.0).max(24.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 24.0), Sense::click());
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

fn snap_name(beats: f64) -> &'static str {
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

fn snap_floor(beat: f64, enabled: bool, grid: f64) -> f64 {
    if !enabled {
        beat.max(0.0)
    } else {
        let g = grid.max(0.0625);
        ((beat / g).floor().max(0.0)) * g
    }
}

fn snap_round(beat: f64, enabled: bool, grid: f64) -> f64 {
    if !enabled {
        beat.max(0.0)
    } else {
        let g = grid.max(0.0625);
        ((beat / g).round().max(0.0)) * g
    }
}

struct AutoSubLaneCtx {
    track_id: Uuid,
    header_left: f32,
    timeline_left: f32,
    timeline_right: f32,
    clip_y1: f32,
    row_bottom: f32,
    viewport_rect: Rect,
    timeline_rect: Rect,
    ppb: f32,
    scroll_beats: f32,
    snap_on: bool,
    snap_beats: f64,
}

fn edit_tempo_lane(
    ui_state: &mut DawUi,
    actions: &mut Vec<UiAction>,
    edit: impl FnOnce(&mut Vec<crate::tempo::TempoPoint>),
) {
    let mut points = ui_state.project.tempo_map.clone();
    edit(&mut points);
    match ui_state.project.set_tempo_map(points) {
        Ok(()) => {
            ui_state.project_changed();
            actions.push(UiAction::ProjectChanged);
        }
        Err(error) => ui_state.status_toast = error,
    }
}

#[cfg(test)]
#[test]
fn tempo_lane_edits_preserve_trimmed_audio_seconds() {
    use crate::model::{Clip, ClipContent, TrackKind};
    use crate::tempo::{TempoPoint, TempoCurve};
    let mut ui = DawUi::new();
    let track = ui.project.add_track(TrackKind::Audio);
    let mut clip = Clip::midi("trim", 0.0, 2.0, vec![]);
    clip.source_offset_beats = 1.0;
    clip.content = ClipContent::Audio { path: "take.wav".into(), peaks: vec![], source_duration_seconds: 3.0 };
    let id = clip.id;
    ui.project.find_track_mut(track).unwrap().clips.push(clip);
    let mut actions = Vec::new();
    ui.checkpoint();
    edit_tempo_lane(&mut ui, &mut actions, |p| p.push(TempoPoint::new(0.0, 60.0, TempoCurve::Step)));
    assert_eq!(ui.project.find_clip(id).unwrap().length_beats, 1.0);
    edit_tempo_lane(&mut ui, &mut actions, Vec::clear);
    assert_eq!(ui.project.find_clip(id).unwrap().length_beats, 2.0);
    assert_eq!(ui.project.find_clip(id).unwrap().source_offset_beats, 1.0);
    assert!(ui.undo());
}

fn automation_section_at(sections: &[SongSection], beat: f64) -> Option<Uuid> {
    sections
        .iter()
        .find(|s| beat >= s.start_beat - 1e-6 && beat <= s.start_beat + s.length_beats + 1e-6)
        .map(|s| s.id)
}

fn automation_target_display(
    target: crate::automation::AutomationTarget,
    project: &crate::model::Project,
    track_id: Uuid,
) -> String {
    match target {
        crate::automation::AutomationTarget::Volume => "Volume".to_string(),
        crate::automation::AutomationTarget::Pan => "Pan".to_string(),
        crate::automation::AutomationTarget::Send { bus } => {
            let name = project
                .routing
                .find_bus(bus)
                .map(|b| b.name.as_str())
                .unwrap_or("Bus");
            format!("Send: {name}")
        }
        crate::automation::AutomationTarget::FxMix { effect }
        | crate::automation::AutomationTarget::FxParameter { effect, .. } => {
            let name = project
                .find_track(track_id)
                .and_then(|t| t.effects.iter().find(|e| e.id == effect))
                .map(|e| e.kind().name())
                .unwrap_or("FX");
            let label = if matches!(target, crate::automation::AutomationTarget::FxMix { .. }) {
                "Mix"
            } else {
                target.short_label()
            };
            format!("{name} {label}")
        }
        crate::automation::AutomationTarget::VstParameter { parameter, .. } => project
            .find_track(track_id).and_then(|track| track.automation.iter().find(|lane| lane.target == target))
            .and_then(|lane| lane.parameter_name.clone()).unwrap_or_else(|| format!("VST3 parameter {parameter}")),
    }
}

fn available_track_automation_targets(
    project: &crate::model::Project,
    track_id: Uuid,
) -> Vec<crate::automation::AutomationTarget> {
    use crate::automation::AutomationTarget;
    let mut list = vec![AutomationTarget::Volume, AutomationTarget::Pan];
    if let Some(route) = project.routing.track_route(track_id) {
        for send in &route.sends {
            let tgt = AutomationTarget::Send { bus: send.bus };
            if !list.contains(&tgt) {
                list.push(tgt);
            }
        }
    }
    if let Some(track) = project.find_track(track_id) {
        for fx in &track.effects {
            let tgt = AutomationTarget::FxMix { effect: fx.id };
            if !list.contains(&tgt) {
                list.push(tgt);
            }
            if let Some((parameter, _)) = fx.settings.automation_knob() {
                list.push(AutomationTarget::FxParameter { effect: fx.id, parameter });
            }
        }
        for lane in &track.automation {
            if !list.contains(&lane.target) {
                list.push(lane.target);
            }
        }
    }
    list
}

pub(super) fn shift_project_section_automation(
    project: &mut crate::model::Project,
    section_id: Uuid,
    delta_beats: f64,
) {
    for track in &mut project.tracks {
        crate::automation::shift_section_points(&mut track.automation, section_id, delta_beats);
    }
    for bus in &mut project.routing.buses {
        crate::automation::shift_section_points(&mut bus.automation, section_id, delta_beats);
    }
    crate::automation::shift_section_points(
        &mut project.master_automation,
        section_id,
        delta_beats,
    );
}

pub(super) fn scale_project_section_automation(
    project: &mut crate::model::Project,
    section_id: Uuid,
    old_start: f64,
    old_len: f64,
    new_start: f64,
    new_len: f64,
) {
    for track in &mut project.tracks {
        crate::automation::scale_section_points(
            &mut track.automation,
            section_id,
            old_start,
            old_len,
            new_start,
            new_len,
        );
    }
    for bus in &mut project.routing.buses {
        crate::automation::scale_section_points(
            &mut bus.automation,
            section_id,
            old_start,
            old_len,
            new_start,
            new_len,
        );
    }
    crate::automation::scale_section_points(
        &mut project.master_automation,
        section_id,
        old_start,
        old_len,
        new_start,
        new_len,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_track_automation_row(
    ui_state: &mut DawUi,
    ui: &mut egui::Ui,
    pt_vp: &egui::Painter,
    pt_tl: &egui::Painter,
    audio: &AudioView,
    ctx: &AutoSubLaneCtx,
    lane: &crate::automation::AutomationLane,
    active_drag: &mut Option<TimelineDragKind>,
    actions: &mut Vec<UiAction>,
) {
    let vis_y0 = ctx.clip_y1.max(ctx.viewport_rect.top());
    let vis_y1 = ctx.row_bottom.min(ctx.viewport_rect.bottom());
    if vis_y1 <= vis_y0 + 2.0 {
        return;
    }
    let full_hdr = Rect::from_min_max(
        Pos2::new(ctx.header_left, ctx.clip_y1),
        Pos2::new(ctx.timeline_left, ctx.row_bottom),
    );
    let vis_hdr = full_hdr.intersect(ctx.viewport_rect);
    let full_lane = Rect::from_min_max(
        Pos2::new(ctx.timeline_left, ctx.clip_y1),
        Pos2::new(ctx.timeline_right, ctx.row_bottom),
    );
    let vis_lane = full_lane.intersect(ctx.timeline_rect);

    pt_vp.rect_filled(full_hdr, 0.0, Color32::from_rgb(246, 249, 255));
    pt_vp.line_segment(
        [
            Pos2::new(ctx.header_left, ctx.clip_y1),
            Pos2::new(ctx.timeline_right, ctx.clip_y1),
        ],
        Stroke::new(1.0_f32, BORDER_SUBTLE),
    );
    pt_tl.rect_filled(
        full_lane,
        0.0,
        Color32::from_rgba_unmultiplied(248, 250, 252, 180),
    );

    let default_v = lane.target.base_value(
        ui_state.project.find_track(ctx.track_id).map_or(&[], |track| track.effects.as_slice())
    );
    if vis_hdr.height() >= 18.0 && vis_hdr.width() >= 60.0 {
        let cur_val = lane.value_at(audio.position_beats, default_v);
        let cur_label = automation_target_display(lane.target, &ui_state.project, ctx.track_id);
        let targets = available_track_automation_targets(&ui_state.project, ctx.track_id);
        let inner_hdr = full_hdr.shrink2(Vec2::new(12.0, 4.0));
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(inner_hdr)
                .layout(egui::Layout::top_down(Align::Min)),
            |ui| {
                ui.set_clip_rect(vis_hdr);
                ui.spacing_mut().item_spacing = Vec2::new(4.0, 3.0);
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt(("arr_auto_tgt", ctx.track_id))
                        .width(96.0)
                        .selected_text(egui::RichText::new(&cur_label).size(10.0))
                        .show_ui(ui, |ui| {
                            for tgt in targets {
                                let lbl = automation_target_display(
                                    tgt,
                                    &ui_state.project,
                                    ctx.track_id,
                                );
                                if ui.selectable_label(tgt == lane.target, lbl).clicked() {
                                    ui_state.checkpoint();
                                    if let Some(track) = ui_state.project.find_track_mut(ctx.track_id)
                                    {
                                        for l in &mut track.automation {
                                            l.visible = false;
                                        }
                                        let chosen =
                                            crate::automation::ensure_lane_mut(&mut track.automation, tgt);
                                        chosen.visible = true;
                                    }
                                    ui_state.project_changed();
                                    actions.push(UiAction::ProjectChanged);
                                }
                            }
                        });
                    let byp_resp = theme::outline_button(
                        ui,
                        if lane.bypassed { "Byp" } else { "On" },
                        18.0,
                    );
                    if byp_resp
                        .on_hover_text("Bypass or enable this automation lane")
                        .clicked()
                    {
                        ui_state.checkpoint();
                        if let Some(track) = ui_state.project.find_track_mut(ctx.track_id)
                            && let Some(l) = track.automation.iter_mut().find(|l| l.id == lane.id)
                        {
                            l.bypassed = !l.bypassed;
                        }
                        ui_state.project_changed();
                        actions.push(UiAction::ProjectChanged);
                    }
                });
                ui.horizontal(|ui| {
                    if theme::outline_button(ui, "+ Pt", 17.0)
                        .on_hover_text("Add automation point at playhead")
                        .clicked()
                    {
                        ui_state.checkpoint();
                        let sec = automation_section_at(
                            &ui_state.project.sections,
                            audio.position_beats,
                        );
                        if let Some(track) = ui_state.project.find_track_mut(ctx.track_id)
                            && let Some(l) = track.automation.iter_mut().find(|l| l.id == lane.id)
                        {
                            let v = l.value_at(audio.position_beats, default_v);
                            l.insert_or_update_point(
                                audio.position_beats,
                                v,
                                crate::automation::AutomationCurve::Linear,
                                sec,
                            );
                        }
                        ui_state.project_changed();
                        actions.push(UiAction::ProjectChanged);
                    }
                    ui.label(theme::text_mono(
                        lane.target.format_value(cur_val),
                        10.0,
                        if lane.bypassed {
                            TEXT_FAINT
                        } else {
                            ACCENT_BLUE
                        },
                    ));
                });
            },
        );
    }

    if vis_lane.width() < 8.0 || vis_lane.height() < 6.0 {
        return;
    }

    let y_top = ctx.clip_y1 + 5.0;
    let y_bot = ctx.row_bottom - 5.0;
    let y_span = (y_bot - y_top).max(1.0);
    let value_to_y = |v: f32| -> f32 { y_bot - lane.target.normalize(v) * y_span };
    let y_to_value = |y: f32| -> f32 { lane.target.denormalize((y_bot - y) / y_span) };
    let beat_to_x =
        |b: f64| -> f32 { ctx.timeline_left + ((b as f32) - ctx.scroll_beats) * ctx.ppb };
    let x_to_beat =
        |x: f32| -> f64 { (ctx.scroll_beats + (x - ctx.timeline_left) / ctx.ppb).max(0.0) as f64 };

    let lane_resp = ui.interact(
        vis_lane,
        ui.id().with(("arr_auto_lane", ctx.track_id, lane.id)),
        Sense::click(),
    );

    let default_y = value_to_y(default_v);
    pt_tl.line_segment(
        [
            Pos2::new(ctx.timeline_left, default_y),
            Pos2::new(ctx.timeline_right, default_y),
        ],
        Stroke::new(1.0_f32, BORDER_SUBTLE),
    );

    let vis_start_b = x_to_beat(ctx.timeline_left);
    let vis_end_b = x_to_beat(ctx.timeline_right);
    let curve_col = if lane.bypassed {
        TEXT_FAINT
    } else {
        ACCENT_BLUE
    };

    // Draw piecewise automation polyline across visible timeline beats
    let mut curve_pts: Vec<Pos2> = Vec::new();
    let x0_v = value_to_y(lane.value_at(vis_start_b, default_v));
    curve_pts.push(Pos2::new(ctx.timeline_left, x0_v));
    for (idx, pt) in lane.points.iter().enumerate() {
        if pt.beat <= vis_start_b {
            continue;
        }
        if pt.beat >= vis_end_b {
            break;
        }
        let px = beat_to_x(pt.beat);
        let py = value_to_y(pt.value);
        if idx > 0 && lane.points[idx - 1].curve == crate::automation::AutomationCurve::Step {
            let prev_y = value_to_y(lane.points[idx - 1].value);
            curve_pts.push(Pos2::new(px, prev_y));
        }
        curve_pts.push(Pos2::new(px, py));
    }
    let end_y = value_to_y(lane.value_at(vis_end_b, default_v));
    curve_pts.push(Pos2::new(ctx.timeline_right, end_y));

    if curve_pts.len() >= 2 {
        let fill_col = curve_col.gamma_multiply(0.10);
        for pair in curve_pts.windows(2) {
            let a = pair[0];
            let b = pair[1];
            pt_tl.add(egui::Shape::convex_polygon(
                vec![a, b, Pos2::new(b.x, y_bot), Pos2::new(a.x, y_bot)],
                fill_col,
                Stroke::NONE,
            ));
        }
        pt_tl.add(egui::Shape::line(curve_pts, Stroke::new(1.75_f32, curve_col)));
    }

    let mut any_pt_hovered = false;
    for pt in &lane.points {
        let px = beat_to_x(pt.beat);
        if px < ctx.timeline_left - 8.0 || px > ctx.timeline_right + 8.0 {
            continue;
        }
        let py = value_to_y(pt.value);
        let pos = Pos2::new(px, py);
        let hit = Rect::from_center_size(pos, Vec2::new(12.0, 12.0)).intersect(ctx.timeline_rect);
        if hit.width() < 2.0 || hit.height() < 2.0 {
            continue;
        }
        let pt_resp = ui.interact(
            hit,
            ui.id().with(("arr_auto_pt", lane.id, pt.id)),
            Sense::click_and_drag(),
        );
        let is_hot = pt_resp.hovered() || pt_resp.dragged();
        if is_hot {
            any_pt_hovered = true;
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }
        let stroke_col = if lane.bypassed {
            TEXT_FAINT
        } else if pt.section.is_some() {
            ACCENT_AMBER
        } else if pt.curve == crate::automation::AutomationCurve::Step {
            ACCENT_PURPLE
        } else {
            ACCENT_BLUE
        };
        let rad = if is_hot { 4.2 } else { 3.2 };
        pt_tl.circle_filled(pos, rad, SURFACE_WHITE);
        pt_tl.circle_stroke(pos, rad, Stroke::new(1.75_f32, stroke_col));

        if pt_resp.drag_started_by(egui::PointerButton::Primary) {
            ui_state.checkpoint();
            *active_drag = Some(TimelineDragKind::AutomationPointDrag {
                track_id: ctx.track_id,
                lane_id: lane.id,
                point_id: pt.id,
                y_top,
                y_bot,
            });
        }
        let sec_tag = pt
            .section
            .and_then(|sid| ui_state.project.sections.iter().find(|s| s.id == sid))
            .map(|s| format!(" · Section: {}", s.name))
            .unwrap_or_default();
        pt_resp.clone().on_hover_text(format!(
            "{} @ beat {:.2} ({:?}{})\nDrag to move · Right-click for curve, section link, or delete",
            lane.target.format_value(pt.value),
            pt.beat,
            pt.curve,
            sec_tag
        ));
        pt_resp.context_menu(|ui| {
            let is_linear = pt.curve == crate::automation::AutomationCurve::Linear;
            if ui
                .button(if is_linear {
                    "Switch Curve to Step"
                } else {
                    "Switch Curve to Linear"
                })
                .clicked()
            {
                ui_state.checkpoint();
                if let Some(t) = ui_state.project.find_track_mut(ctx.track_id)
                    && let Some(l) = t.automation.iter_mut().find(|l| l.id == lane.id)
                    && let Some(p) = l.points.iter_mut().find(|p| p.id == pt.id)
                {
                    p.curve = if is_linear {
                        crate::automation::AutomationCurve::Step
                    } else {
                        crate::automation::AutomationCurve::Linear
                    };
                }
                ui_state.project_changed();
                actions.push(UiAction::ProjectChanged);
                ui.close();
            }
            if pt.section.is_some() {
                if ui.button("Unbind from Section").clicked() {
                    ui_state.checkpoint();
                    if let Some(t) = ui_state.project.find_track_mut(ctx.track_id)
                        && let Some(l) = t.automation.iter_mut().find(|l| l.id == lane.id)
                        && let Some(p) = l.points.iter_mut().find(|p| p.id == pt.id)
                    {
                        p.section = None;
                    }
                    ui_state.project_changed();
                    actions.push(UiAction::ProjectChanged);
                    ui.close();
                }
            } else if let Some(sec_id) = automation_section_at(&ui_state.project.sections, pt.beat)
                && ui.button("Bind to Overlapping Section").clicked()
            {
                ui_state.checkpoint();
                if let Some(t) = ui_state.project.find_track_mut(ctx.track_id)
                    && let Some(l) = t.automation.iter_mut().find(|l| l.id == lane.id)
                    && let Some(p) = l.points.iter_mut().find(|p| p.id == pt.id)
                {
                    p.section = Some(sec_id);
                }
                ui_state.project_changed();
                actions.push(UiAction::ProjectChanged);
                ui.close();
            }
            if ui.button("Reset to Default").clicked() {
                ui_state.checkpoint();
                if let Some(t) = ui_state.project.find_track_mut(ctx.track_id)
                    && let Some(l) = t.automation.iter_mut().find(|l| l.id == lane.id)
                    && let Some(p) = l.points.iter_mut().find(|p| p.id == pt.id)
                {
                    p.value = default_v;
                }
                ui_state.project_changed();
                actions.push(UiAction::ProjectChanged);
                ui.close();
            }
            ui.separator();
            if ui.button("Delete Automation Point").clicked() {
                ui_state.checkpoint();
                if let Some(t) = ui_state.project.find_track_mut(ctx.track_id)
                    && let Some(l) = t.automation.iter_mut().find(|l| l.id == lane.id)
                {
                    l.points.retain(|p| p.id != pt.id);
                }
                ui_state.project_changed();
                actions.push(UiAction::ProjectChanged);
                ui.close();
            }
        });
    }

    if lane_resp.double_clicked()
        && !any_pt_hovered
        && let Some(pos) = lane_resp.interact_pointer_pos()
    {
        let beat = snap_round(x_to_beat(pos.x), ctx.snap_on, ctx.snap_beats).max(0.0);
        let val = y_to_value(pos.y);
        let sec = automation_section_at(&ui_state.project.sections, beat);
        ui_state.checkpoint();
        if let Some(t) = ui_state.project.find_track_mut(ctx.track_id)
            && let Some(l) = t.automation.iter_mut().find(|l| l.id == lane.id)
        {
            l.insert_or_update_point(beat, val, crate::automation::AutomationCurve::Linear, sec);
        }
        ui_state.project_changed();
        actions.push(UiAction::ProjectChanged);
    }

    let menu_beat = lane_resp.id.with("menu_beat");
    if lane_resp.secondary_clicked() && let Some(pos) = lane_resp.interact_pointer_pos() {
        ui.data_mut(|data| data.insert_temp(menu_beat, x_to_beat(pos.x)));
    }
    let _ = lane_resp.context_menu(|ui| {
        if ui.button("Add Point at Cursor").clicked()
            && let Some(ctx_beat) = ui.data(|data| data.get_temp(menu_beat))
        {
            let beat = snap_round(ctx_beat, ctx.snap_on, ctx.snap_beats).max(0.0);
            let sec = automation_section_at(&ui_state.project.sections, beat);
            ui_state.checkpoint();
            if let Some(t) = ui_state.project.find_track_mut(ctx.track_id)
                && let Some(l) = t.automation.iter_mut().find(|l| l.id == lane.id)
            {
                let v = l.value_at(beat, default_v);
                l.insert_or_update_point(beat, v, crate::automation::AutomationCurve::Linear, sec);
            }
            ui_state.project_changed();
            actions.push(UiAction::ProjectChanged);
            ui.close();
        }
        if ui
            .button(if lane.bypassed {
                "Enable Automation Lane"
            } else {
                "Bypass Automation Lane"
            })
            .clicked()
        {
            ui_state.checkpoint();
            if let Some(t) = ui_state.project.find_track_mut(ctx.track_id)
                && let Some(l) = t.automation.iter_mut().find(|l| l.id == lane.id)
            {
                l.bypassed = !l.bypassed;
            }
            ui_state.project_changed();
            actions.push(UiAction::ProjectChanged);
            ui.close();
        }
        if !lane.points.is_empty() && ui.button("Clear All Points").clicked() {
            ui_state.checkpoint();
            if let Some(t) = ui_state.project.find_track_mut(ctx.track_id)
                && let Some(l) = t.automation.iter_mut().find(|l| l.id == lane.id)
            {
                l.points.clear();
            }
            ui_state.project_changed();
            actions.push(UiAction::ProjectChanged);
            ui.close();
        }
    });
}
