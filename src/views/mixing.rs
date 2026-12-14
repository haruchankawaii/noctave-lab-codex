use crate::automation::{AutomationTarget, MAX_VOLUME};
use crate::model::{AudioInputSource, Track, TrackKind};
use crate::synth::NativeInstrument;
use crate::phosphor::regular as icons;
use crate::routing::{self, MixerBus, MixerNode, RoutingDestination};
use crate::theme::{self, colors};
use crate::ui::{AssistantModal, AudioView, DawUi, MixFilter, UiAction};
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, Margin, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2,
};
use uuid::Uuid;

fn fader_position(gain: f32) -> f32 {
    (gain / MAX_VOLUME).clamp(0.0, 1.0).cbrt()
}

fn fader_gain(position: f32) -> f32 {
    MAX_VOLUME * position.clamp(0.0, 1.0).powi(3)
}

pub(super) fn gain_label(gain: f32) -> String {
    if gain <= 0.0 {
        return "−∞ dB".into();
    }
    let db = 20.0 * gain.log10();
    if db.abs() < 0.05 {
        "0.0 dB".into()
    } else {
        format!("{db:+.1} dB")
    }
}

const STRIP_WIDTH: f32 = 144.0;

pub fn show(
    ui_state: &mut DawUi,
    ui: &mut egui::Ui,
    audio: &AudioView,
    actions: &mut Vec<UiAction>,
) {
    theme::workspace_frame()
        .inner_margin(Margin::ZERO)
        .show(ui, |ui| {
            let track_count = ui_state
                .project
                .tracks
                .iter()
                .filter(|t| t.kind != TrackKind::Idea)
                .count();
            let bus_count = ui_state.project.routing.buses.len();
            let total_channels = track_count + bus_count + 1;

            egui::Frame::NONE
                .fill(colors().panel)
                .stroke(Stroke::new(1.0_f32, colors().line))
                .corner_radius(CornerRadius::ZERO)
                .inner_margin(Margin::symmetric(14, 8))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;

                        ui.label(theme::text_bold("Mixing", 14.5, colors().text));

                        // "N channels" count badge
                        egui::Frame::NONE
                            .fill(colors().side)
                            .stroke(Stroke::new(1.0_f32, colors().line))
                            .corner_radius(CornerRadius::same(7))
                            .inner_margin(Margin::symmetric(8, 3))
                            .show(ui, |ui| {
                                ui.label(theme::text_semibold(
                                    format!("{total_channels} {}", if total_channels == 1 { "channel" } else { "channels" }),
                                    11.0,
                                    colors().muted,
                                ));
                            });

                        // Segmented Filter Switcher: All | Track | Bus
                        egui::Frame::NONE
                            .fill(colors().side)
                            .stroke(Stroke::new(1.0_f32, colors().line))
                            .corner_radius(CornerRadius::same(5))
                            .inner_margin(Margin::same(2))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 2.0;
                                    for (flt, lbl) in [
                                        (MixFilter::Semua, "All"),
                                        (MixFilter::Track, "Tracks"),
                                        (MixFilter::Bus, "Buses"),
                                    ] {
                                        if filter_segment(ui, lbl, ui_state.mix_filter == flt)
                                            .clicked()
                                        {
                                            ui_state.mix_filter = flt;
                                        }
                                    }
                                });
                            });

                        ui.allocate_ui_with_layout(
                            Vec2::new(ui.available_size_before_wrap().x.max(221.0), 30.0),
                            egui::Layout::right_to_left(Align::Center),
                            |ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;

                            let assist_resp = theme::primary_button(ui, "Mix assistant", 30.0);
                            if theme::active_pill_button(ui, "Mono", ui_state.monitor_mono, 28.0)
                                .on_hover_text("Listen to the master output in mono")
                                .clicked()
                            {
                                ui_state.monitor_mono = !ui_state.monitor_mono;
                            }
                            let assist_id = ui.make_persistent_id("mix_assistant_menu");
                            egui::Popup::menu(&assist_resp).id(assist_id).show(|ui| {
                                ui.set_min_width(195.0);
                                if ui.button("Mix Assistant Analysis...").clicked() {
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
                            });

                            if theme::outline_button(ui, "+ Bus", 30.0)
                                .on_hover_text("Add a new auxiliary / submix bus")
                                .clicked()
                            {
                                ui_state.checkpoint();
                                let n = ui_state.project.routing.buses.len() + 1;
                                if let Ok(bus_id) =
                                    routing::add_bus(&mut ui_state.project, format!("Bus {n}"))
                                {
                                    ui_state.selected_mixer_node = Some(MixerNode::Bus(bus_id));
                                    ui_state.project_changed();
                                    actions.push(UiAction::ProjectChanged);
                                }
                            }
                        });
                    });
                });

            // ── 2. Channel Strips Horizontal Scroll Area ──
            let pad = 10.0;
            egui::Frame::NONE
                .fill(colors().side)
                .inner_margin(Margin::same(pad as i8))
                .show(ui, |ui| {
                    // Keep the stereo output within reach while navigating a large session.
                    let mut area = ui.available_rect_before_wrap();
                    area.max.y = area.max.y.max(area.top() + 356.0);
                    let pin_master = area.width() >= STRIP_WIDTH * 3.0 + 12.0;
                    let mut bank = area;
                    if pin_master {
                        bank.max.x -= STRIP_WIDTH + 8.0;
                    }
                    // A whole number of strips fits before the output gutter at scroll origin.
                    let visible = ((bank.width() + 1.0) / (STRIP_WIDTH + 1.0)).floor().max(1.0);
                    let scale = ui.ctx().pixels_per_point();
                    let strip_w = (((bank.width() + 1.0) / visible - 1.0) * scale).floor()
                        / scale;
                    let strip_w = strip_w.clamp(STRIP_WIDTH, STRIP_WIDTH + 36.0);
                    let mut channels = ui.new_child(egui::UiBuilder::new()
                        .max_rect(bank).layout(egui::Layout::top_down(Align::Min)));
                    channels.set_clip_rect(bank.intersect(ui.clip_rect()));
                    egui::ScrollArea::horizontal()
                        .id_salt("mixing_strips_scroll")
                        .auto_shrink([false, false])
                        .show(&mut channels, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 1.0;

                                let show_tracks = matches!(
                                    ui_state.mix_filter,
                                    MixFilter::Semua | MixFilter::Track
                                );
                                let show_buses = matches!(
                                    ui_state.mix_filter,
                                    MixFilter::Semua | MixFilter::Bus
                                );

                                if show_tracks {
                                    let track_ids: Vec<Uuid> = ui_state
                                        .project
                                        .tracks
                                        .iter()
                                        .filter(|t| t.kind != TrackKind::Idea)
                                        .map(|t| t.id)
                                        .collect();

                                    for (idx, tid) in track_ids.into_iter().enumerate() {
                                        draw_track_strip(ui_state, ui, audio, actions, tid, idx + 1, strip_w);
                                    }
                                }

                                if show_buses {
                                    let bus_ids: Vec<Uuid> = ui_state
                                        .project
                                        .routing
                                        .buses
                                        .iter()
                                        .map(|b| b.id)
                                        .collect();

                                    for (idx, bid) in bus_ids.into_iter().enumerate() {
                                        draw_bus_strip(ui_state, ui, audio, actions, bid, idx + 1, strip_w);
                                    }
                                }

                                if !pin_master {
                                    draw_master_strip(ui_state, ui, audio, actions);
                                }
                            });
                        });
                    if pin_master {
                        let mut output = area;
                        output.min.x = output.right() - STRIP_WIDTH;
                        let mut master = ui.new_child(egui::UiBuilder::new()
                            .max_rect(output).layout(egui::Layout::top_down(Align::Min)));
                        master.set_clip_rect(output.intersect(ui.clip_rect()));
                        draw_master_strip(ui_state, &mut master, audio, actions);
                    }
                    ui.advance_cursor_after_rect(area);
                });
        });
}

fn track_subtitle(t: &Track) -> String {
    match t.kind {
        TrackKind::Midi => {
            if let Some(plug) = &t.plugin {
                plug.name.clone()
            } else if let Some(nat) = &t.native_instrument {
                match nat {
                    NativeInstrument::Synth(_) => "Noctave Synth".into(),
                    NativeInstrument::Drums(_) => "Noctave Drums".into(),
                }
            } else {
                "No instrument".into()
            }
        }
        TrackKind::Audio => match t.audio_input {
            Some(AudioInputSource::Stereo) => "Input 1-2 · stereo".into(),
            Some(AudioInputSource::Mono1) | None => "Input 1 · mono".into(),
            Some(AudioInputSource::Mono2) => "Input 2 · mono".into(),
        },
        TrackKind::Idea => "Idea lane".into(),
    }
}

pub(crate) fn mixer_channel_meter(
    node: MixerNode,
    project: &crate::model::Project,
    audio: &AudioView,
) -> (f32, f32, bool) {
    let playback = match node {
        MixerNode::Master => Some([audio.peak_left, audio.peak_right]),
        MixerNode::Track(id) | MixerNode::Bus(id) => audio.channel_peaks.get(&id).copied(),
    };
    match node {
        MixerNode::Master => {
            let [l, r] = playback.unwrap_or([0.0, 0.0]);
            (l.clamp(0.0, 1.0), r.clamp(0.0, 1.0), true)
        }
        MixerNode::Track(tid) => {
            let input_lr = if let Some(t) = project.find_track(tid)
                && matches!(t.kind, TrackKind::Audio | TrackKind::Idea)
                && (t.armed || t.monitor)
            {
                let ch_max = audio.input_peak_channels[0].max(audio.input_peak_channels[1]);
                Some(match t.audio_input {
                    Some(AudioInputSource::Mono1) => {
                        let p = if ch_max > 0.0 {
                            audio.input_peak_channels[0]
                        } else {
                            audio.input_peak
                        };
                        (p, p)
                    }
                    Some(AudioInputSource::Mono2) => {
                        let p = if ch_max > 0.0 {
                            audio.input_peak_channels[1]
                        } else {
                            audio.input_peak
                        };
                        (p, p)
                    }
                    Some(AudioInputSource::Stereo) | None => {
                        if ch_max > 0.0 {
                            (audio.input_peak_channels[0], audio.input_peak_channels[1])
                        } else {
                            (audio.input_peak, audio.input_peak)
                        }
                    }
                })
            } else {
                None
            };
            match (playback, input_lr) {
                (Some([pl, pr]), Some((il, ir))) => {
                    (pl.max(il).clamp(0.0, 1.0), pr.max(ir).clamp(0.0, 1.0), true)
                }
                (Some([pl, pr]), None) => (pl.clamp(0.0, 1.0), pr.clamp(0.0, 1.0), true),
                (None, Some((il, ir))) => (il.clamp(0.0, 1.0), ir.clamp(0.0, 1.0), true),
                (None, None) => (0.0, 0.0, false),
            }
        }
        MixerNode::Bus(_) => {
            if let Some([pl, pr]) = playback {
                (pl.clamp(0.0, 1.0), pr.clamp(0.0, 1.0), true)
            } else {
                (0.0, 0.0, false)
            }
        }
    }
}

fn draw_track_strip(
    ui_state: &mut DawUi,
    ui: &mut egui::Ui,
    audio: &AudioView,
    actions: &mut Vec<UiAction>,
    track_id: Uuid,
    slot_number: usize,
    strip_w: f32,
) {
    let Some(t) = ui_state.project.find_track(track_id) else {
        return;
    };
    let name = t.name.clone();
    let subtitle = track_subtitle(t);
    let (icon, accent) = theme::track_identity(t);
    let mut gain = t.gain;
    let mut pan = t.pan;
    let mut muted = t.muted;
    let mut solo = t.solo;

    let node = MixerNode::Track(track_id);
    let selected = super::active_mixer_node(ui_state) == node;
    let out_dest = ui_state
        .project
        .routing
        .output(node)
        .unwrap_or(RoutingDestination::Master);
    let out_label = dest_name(&ui_state.project.routing.buses, out_dest);
    let index_txt = format!("{slot_number:02}");

    let res = draw_strip_shell(
        ui_state,
        ui,
        audio,
        actions,
        strip_w,
        node,
        icon,
        &index_txt,
        &name,
        &subtitle,
        accent,
        selected,
        &mut gain,
        &mut pan,
        Some((&mut muted, &mut solo)),
        Some((out_dest, &out_label)),
    );

    if res.clicked_strip {
        ui_state.select_track(track_id);
        ui_state.selected_mixer_node = Some(node);
    }
    if res.values_changed {
        if let Some(t) = ui_state.project.find_track_mut(track_id) {
            t.gain = gain;
            t.pan = pan.clamp(-1.0, 1.0);
            t.muted = muted;
            t.solo = solo;
        }
        ui_state.project_changed();
        actions.push(UiAction::ProjectChanged);
    }
    let menu_id = ui.make_persistent_id(("mixer_track_menu", ui_state.project.id, track_id));
    if (res.context_clicked || egui::Popup::is_id_open(ui.ctx(), menu_id))
        && let Some(track) = ui_state.project.find_track(track_id).cloned()
    {
        if res.context_clicked {
            ui_state.select_track(track_id);
        }
        let popup = super::arrange::track_popup(ui, menu_id, res.context_clicked);
        let bpb = ui_state.project.beats_per_bar().max(0.25);
        super::arrange::track_header_context_menu(ui_state, popup, &track, bpb, audio.position_beats, actions);
    }
}

fn draw_bus_strip(
    ui_state: &mut DawUi,
    ui: &mut egui::Ui,
    audio: &AudioView,
    actions: &mut Vec<UiAction>,
    bus_id: Uuid,
    slot_number: usize,
    strip_w: f32,
) {
    let Some(bus) = ui_state.project.routing.find_bus(bus_id) else {
        return;
    };
    let name = bus.name.clone();
    let out_dest = bus.output;
    let mut gain = bus.gain;
    let mut pan = bus.pan;
    let mut muted = bus.muted;
    let mut solo = bus.solo;

    let node = MixerNode::Bus(bus_id);
    let selected = super::active_mixer_node(ui_state) == node;
    let out_label = dest_name(&ui_state.project.routing.buses, out_dest);
    let index_txt = format!("B{slot_number}");

    let res = draw_strip_shell(
        ui_state,
        ui,
        audio,
        actions,
        strip_w,
        node,
        icons::SLIDERS_HORIZONTAL,
        &index_txt,
        &name,
        "Auxiliary bus",
        colors().amber,
        selected,
        &mut gain,
        &mut pan,
        Some((&mut muted, &mut solo)),
        Some((out_dest, &out_label)),
    );

    if res.clicked_strip {
        ui_state.selected_mixer_node = Some(node);
    }
    if res.values_changed {
        if let Some(b) = ui_state.project.routing.find_bus_mut(bus_id) {
            b.gain = gain;
            b.pan = pan.clamp(-1.0, 1.0);
            b.muted = muted;
            b.solo = solo;
        }
        ui_state.project_changed();
        actions.push(UiAction::ProjectChanged);
    }
}

fn draw_master_strip(
    ui_state: &mut DawUi,
    ui: &mut egui::Ui,
    audio: &AudioView,
    actions: &mut Vec<UiAction>,
) {
    let node = MixerNode::Master;
    let selected = super::active_mixer_node(ui_state) == node;
    let mut gain = ui_state.project.master_gain;
    let mut pan = 0.0_f32;

    let res = draw_strip_shell(
        ui_state,
        ui,
        audio,
        actions,
        STRIP_WIDTH,
        node,
        icons::SPEAKER_HIGH,
        "OUT",
        "Master",
        "Stereo output",
        colors().text,
        selected,
        &mut gain,
        &mut pan,
        None,
        None,
    );

    if res.clicked_strip {
        ui_state.selected_mixer_node = Some(node);
    }
    if res.values_changed {
        ui_state.project.master_gain = gain;
        ui_state.project_changed();
        actions.push(UiAction::ProjectChanged);
    }
}

struct StripOutcome {
    clicked_strip: bool,
    context_clicked: bool,
    values_changed: bool,
}

fn channel_lanes_mut(project: &mut crate::model::Project, node: MixerNode) -> Option<&mut Vec<crate::automation::AutomationLane>> {
    match node {
        MixerNode::Track(id) => Some(&mut project.find_track_mut(id)?.automation),
        MixerNode::Bus(id) => Some(&mut project.routing.find_bus_mut(id)?.automation),
        MixerNode::Master => Some(&mut project.master_automation),
    }
}

fn edit_channel_automation(state: &mut DawUi, ui: &mut egui::Ui, node: MixerNode, beat: f64, actions: &mut Vec<UiAction>) {
    use crate::automation::{AutomationCurve, AutomationLane, AutomationTarget};
    let Some(current) = channel_lanes_mut(&mut state.project, node) else { return };
    let mut lanes = current.clone();
    let mut targets = vec![(AutomationTarget::Volume, "Volume".to_owned()), (AutomationTarget::Pan, "Pan".to_owned())];
    for send in state.project.routing.sends(node) {
        if let Some(bus) = state.project.routing.find_bus(send.bus) {
            targets.push((AutomationTarget::Send { bus: bus.id }, format!("Send to {}", bus.name)));
        }
    }
    let rack = crate::routing::effect_chain(&state.project, node).unwrap_or(&[]);
    for fx in rack {
        targets.push((AutomationTarget::FxMix { effect: fx.id }, format!("{} mix", fx.kind().name())));
        if let Some((parameter, _)) = fx.settings.automation_knob() {
            targets.push((
                AutomationTarget::FxParameter { effect: fx.id, parameter },
                format!("{} {}", fx.kind().name(), parameter.label()),
            ));
        }
    }
    for lane in &lanes {
        if let AutomationTarget::VstParameter { parameter, .. } = lane.target {
            let name = lane.parameter_name.clone().unwrap_or_else(|| format!("VST3 parameter {parameter}"));
            targets.push((lane.target, name));
        }
    }
    ui.set_min_width(290.0);
    ui.heading("Channel automation");
    let mut changed = false;
    egui::ScrollArea::vertical().max_height(350.0).show(ui, |ui| {
        for (target, label) in targets {
            ui.push_id(target, |ui| {
                ui.horizontal(|ui| {
                    ui.label(label);
                    if ui.button("Add point at playhead").clicked() {
                        let index = lanes.iter().position(|lane| lane.target == target).unwrap_or_else(|| {
                            lanes.push(AutomationLane::new(target));
                            lanes.len() - 1
                        });
                        let lane = &mut lanes[index];
                        let value = lane.value_at(beat, target.base_value(rack));
                        lane.insert_or_update_point(beat, value, AutomationCurve::Linear, None);
                        changed = true;
                    }
                });
                if let Some(lane) = lanes.iter_mut().find(|lane| lane.target == target) {
                    changed |= ui.checkbox(&mut lane.bypassed, "Bypass").changed();
                    let (lo, hi) = target.bounds();
                    lane.points.retain_mut(|point| {
                        let mut remove = false;
                        ui.push_id(point.id, |ui| ui.horizontal(|ui| {
                            changed |= ui.add(egui::DragValue::new(&mut point.beat).speed(0.125).range(0.0..=f64::MAX).suffix(" beats")).changed();
                            changed |= ui.add(egui::DragValue::new(&mut point.value).speed(0.01).range(lo..=hi)).changed();
                            if ui.button(point.curve.label()).clicked() {
                                point.curve = match point.curve { AutomationCurve::Linear => AutomationCurve::Step, AutomationCurve::Step => AutomationCurve::Linear };
                                changed = true;
                            }
                            remove = ui.small_button("Remove").clicked();
                        }));
                        changed |= remove;
                        !remove
                    });
                    lane.sort_points();
                }
                ui.separator();
            });
        }
    });
    if changed {
        state.checkpoint();
        *channel_lanes_mut(&mut state.project, node).expect("Selected mixer channel exists") = lanes;
        state.project_changed();
        actions.push(UiAction::ProjectChanged);
    }
}

#[test]
fn mixer_point_edits_reach_bus_and_master_automation() {
    use crate::automation::{AutomationCurve, AutomationLane, AutomationTarget};
    let mut project = crate::model::Project::new();
    let bus = crate::routing::add_bus(&mut project, "Bus").unwrap();
    for node in [MixerNode::Bus(bus), MixerNode::Master] {
        let lanes = channel_lanes_mut(&mut project, node).unwrap();
        lanes.push(AutomationLane::new(AutomationTarget::Volume));
        lanes[0].insert_or_update_point(0.0, 0.25, AutomationCurve::Linear, None);
        lanes[0].insert_or_update_point(2.0, 0.75, AutomationCurve::Linear, None);
    }
    for lanes in [&project.master_automation, &project.routing.find_bus(bus).unwrap().automation] {
        assert_eq!(lanes[0].value_at(1.0, 1.0), 0.5);
    }
    project.validate().unwrap();
}

#[allow(clippy::too_many_arguments)]
fn draw_strip_shell(
    ui_state: &mut DawUi,
    ui: &mut egui::Ui,
    audio: &AudioView,
    actions: &mut Vec<UiAction>,
    strip_w: f32,
    node: MixerNode,
    header_icon: &str,
    index_txt: &str,
    name: &str,
    subtitle: &str,
    accent: Color32,
    selected: bool,
    gain: &mut f32,
    pan: &mut f32,
    mute_solo: Option<(&mut bool, &mut bool)>,
    output_info: Option<(RoutingDestination, &str)>,
) -> StripOutcome {
    let mut clicked_strip = false;
    let mut values_changed = false;

    // ScrollArea can provide infinite height. Always size from the visible
    // clip so every channel, including master, has the same usable travel.
    let strip_h = (ui.clip_rect().bottom() - ui.cursor().top() - 18.0).clamp(338.0, 1100.0);

    let (card_rect, card_resp) =
        ui.allocate_exact_size(Vec2::new(strip_w, strip_h), Sense::click());
    let mut context_clicked = card_resp.secondary_clicked();
    if card_resp.clicked() {
        clicked_strip = true;
    }

    let p = ui.painter().clone();
    p.rect_filled(card_rect, CornerRadius::ZERO, if selected { colors().soft } else { colors().panel });
    p.hline(card_rect.x_range(),card_rect.top()+1.5,Stroke::new(3.0_f32,accent));
    p.vline(card_rect.right(),card_rect.y_range(),Stroke::new(1.0_f32,colors().line));

    let inner = card_rect.shrink2(Vec2::new(10.0, 10.0));
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(egui::Layout::top_down(Align::Min)),
        |ui| {
            ui.set_width(inner.width());
            ui.spacing_mut().item_spacing.y = 5.0;

            // 1. Top Row: Type Icon box on left + Channel Index (01.. / OUT) on right
            let (top_r, _) = ui.allocate_exact_size(Vec2::new(inner.width(), 18.0), Sense::hover());
            let ico_rect = Rect::from_min_size(top_r.min, Vec2::splat(16.0));
            ui.painter().text(
                ico_rect.center(), Align2::CENTER_CENTER,
                header_icon, theme::font_regular(15.5), accent,
            );
            let channel_lanes: &[crate::automation::AutomationLane] = match node {
                MixerNode::Track(id) => ui_state
                    .project
                    .find_track(id)
                    .map(|t| t.automation.as_slice())
                    .unwrap_or(&[]),
                MixerNode::Bus(id) => ui_state
                    .project
                    .routing
                    .find_bus(id)
                    .map(|b| b.automation.as_slice())
                    .unwrap_or(&[]),
                MixerNode::Master => &ui_state.project.master_automation,
            };
            let active_lanes = channel_lanes.iter().filter(|lane| !lane.bypassed && !lane.points.is_empty());
            let active = active_lanes.clone().next().is_some();
            let auto_vol = channel_lanes
                .iter()
                .find(|l| {
                    !l.bypassed
                        && !l.points.is_empty()
                        && l.target == crate::automation::AutomationTarget::Volume
                })
                .map(|l| l.value_at(audio.position_beats, *gain));
            let badge_r = Rect::from_min_size(
                Pos2::new(ico_rect.right() + 5.0, top_r.center().y - 7.0),
                Vec2::new(34.0, 14.0),
            );
            if active { ui.painter().rect_filled(badge_r, 3, colors().soft); }
            ui.painter().rect_stroke(
                badge_r,
                CornerRadius::same(4),
                Stroke::new(1.0_f32, colors().outline),
                StrokeKind::Inside,
            );
            ui.painter().text(
                badge_r.center(),
                Align2::CENTER_CENTER,
                "AUTO",
                theme::font_semibold(7.5),
                if active { colors().accent } else { colors().faint },
            );
            let badge = ui.interact(badge_r, ui.id().with(("mix_auto_badge", node)), Sense::click())
                .on_hover_ui(|ui| {
                    ui.label("Edit channel automation");
                    for lane in active_lanes {
                        let value = lane.value_at(audio.position_beats, lane.target.default_value());
                        ui.label(format!("{}: {}", lane.target.short_label(), lane.target.format_value(value)));
                    }
                });
            egui::Popup::menu(&badge).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
                edit_channel_automation(ui_state, ui, node, audio.position_beats, actions);
            });
            ui.painter().text(
                Pos2::new(top_r.right(), top_r.center().y),
                Align2::RIGHT_CENTER,
                index_txt,
                theme::font_mono(10.0),
                if selected { colors().accent } else { colors().faint },
            );

            // 2. Title + Instrument/Source Subtitle
            let (title_r, title_resp) =
                ui.allocate_exact_size(Vec2::new(inner.width(), 31.0), Sense::click());
            context_clicked |= title_resp.secondary_clicked();
            if title_resp.clicked() {
                clicked_strip = true;
            }
            title_resp.on_hover_text(format!("{name}\n{subtitle}"));
            let tp = ui.painter().with_clip_rect(title_r);
            theme::cell_label(&tp, Pos2::new(title_r.left(), title_r.top() + 8.0),
                title_r.right(), name, theme::font_bold(12.5), colors().text);
            theme::cell_label(&tp, Pos2::new(title_r.left(), title_r.top() + 23.0),
                title_r.right(), subtitle, theme::font_regular(10.0), colors().muted);

            // 3. Pan, mute, and solo
            if let Some((muted, solo)) = mute_solo {
                let pan_lbl = AutomationTarget::Pan.format_value(*pan);
                let (pan_row, _) =
                    ui.allocate_exact_size(Vec2::new(inner.width(), 18.0), Sense::hover());
                ui.painter().text(
                    Pos2::new(pan_row.left(), pan_row.center().y),
                    Align2::LEFT_CENTER,
                    "PAN",
                    theme::font_semibold(9.5),
                    colors().faint,
                );
                ui.painter().text(
                    Pos2::new(pan_row.right(), pan_row.center().y),
                    Align2::RIGHT_CENTER,
                    &pan_lbl,
                    theme::font_mono(9.5),
                    colors().muted,
                );
                let slider_rect = Rect::from_min_max(
                    Pos2::new(pan_row.left() + 26.0, pan_row.top()),
                    Pos2::new(pan_row.right() - 24.0, pan_row.bottom()),
                );
                let pan_resp = ui
                    .interact(
                        slider_rect,
                        ui.id().with(("mix_pan", node)),
                        Sense::click_and_drag(),
                    )
                    .on_hover_text("Drag left/right to pan · Double-click to center");
                let track = Rect::from_min_size(
                    Pos2::new(slider_rect.left(), slider_rect.center().y - 1.5),
                    Vec2::new(slider_rect.width(), 3.0),
                );
                ui.painter().rect_filled(track, CornerRadius::same(1), colors().line);
                let cx = slider_rect.center().x;
                let val_x = cx + (*pan) * (slider_rect.width() * 0.5 - 5.0);
                let knob_pos = Pos2::new(val_x, slider_rect.center().y);
                ui.painter().circle_filled(knob_pos, 5.0, colors().panel);
                ui.painter().circle_stroke(
                    knob_pos,
                    5.0,
                    Stroke::new(
                        1.4_f32,
                        if pan_resp.hovered() || pan_resp.dragged() {
                            colors().accent
                        } else {
                            colors().accent
                        },
                    ),
                );
                if pan_resp.drag_started() {
                    ui_state.checkpoint();
                }
                if pan_resp.double_clicked() {
                    ui_state.checkpoint();
                    *pan = 0.0;
                    values_changed = true;
                } else if (pan_resp.dragged() || pan_resp.clicked())
                    && let Some(pt) = pan_resp.interact_pointer_pos() {
                        let norm = ((pt.x - slider_rect.left()) / slider_rect.width().max(1.0)) * 2.0 - 1.0;
                        *pan = norm.clamp(-1.0, 1.0);
                        values_changed = true;
                    }

                // Side-by-side mute and solo
                let (ms_row, _) =
                    ui.allocate_exact_size(Vec2::new(inner.width(), 24.0), Sense::hover());
                let bw = (inner.width() - 6.0) * 0.5;
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(ms_row)
                        .layout(egui::Layout::left_to_right(Align::Center)),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if strip_pill_btn(
                            ui,
                            bw,
                            23.0,
                            "M",
                            *muted,
                            colors().amber,
                        )
                        .clicked()
                        {
                            ui_state.checkpoint();
                            *muted = !*muted;
                            values_changed = true;
                        }
                        if strip_pill_btn(ui, bw, 23.0, "S", *solo, colors().accent).clicked() {
                            ui_state.checkpoint();
                            *solo = !*solo;
                            values_changed = true;
                        }
                    },
                );
            } else {
                // Master uses the same row heights as tracks and buses.
                let (pan_row, _) =
                    ui.allocate_exact_size(Vec2::new(inner.width(), 18.0), Sense::hover());
                ui.painter().text(
                    Pos2::new(pan_row.left(), pan_row.center().y),
                    Align2::LEFT_CENTER,
                    "PAN",
                    theme::font_semibold(9.5),
                    colors().faint,
                );
                ui.painter().text(
                    Pos2::new(pan_row.right(), pan_row.center().y),
                    Align2::RIGHT_CENTER,
                    "C",
                    theme::font_mono(9.5),
                    colors().muted,
                );
                let slider_rect = Rect::from_min_max(
                    Pos2::new(pan_row.left() + 26.0, pan_row.top()),
                    Pos2::new(pan_row.right() - 24.0, pan_row.bottom()),
                );
                let track = Rect::from_min_size(
                    Pos2::new(slider_rect.left(), slider_rect.center().y - 1.5),
                    Vec2::new(slider_rect.width(), 3.0),
                );
                ui.painter().rect_filled(track, CornerRadius::same(1), colors().line);
                ui.painter().circle_filled(slider_rect.center(), 5.0, colors().panel);
                ui.painter().circle_stroke(
                    slider_rect.center(),
                    5.0,
                    Stroke::new(1.4_f32, colors().accent),
                );

                let (ms_row, _) =
                    ui.allocate_exact_size(Vec2::new(inner.width(), 24.0), Sense::hover());
                let bw = (inner.width() - 6.0) * 0.5;
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(ms_row)
                        .layout(egui::Layout::left_to_right(Align::Center)),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let _ = strip_pill_btn(ui, bw, 23.0, "M", false, colors().amber);
                        let _ = strip_pill_btn(ui, bw, 23.0, "S", false, colors().accent);
                    },
                );
            }

            // 4. Gain fader and stereo meter
            let fader_h = strip_h - 184.0;
            let (fader_area, _) =
                ui.allocate_exact_size(Vec2::new(inner.width(), fader_h), Sense::hover());

            let scale_x = fader_area.left() + 22.0;
            let top_y = fader_area.top() + if fader_h > 250.0 { 18.0 } else { 8.0 };
            let bot_y = fader_area.bottom() - if fader_h > 250.0 { 18.0 } else { 8.0 };
            let span_y = (bot_y - top_y).max(1.0);
            let y_for_gain = |gain| bot_y - fader_position(gain) * span_y;
            for (gain_at_tick, label) in [
                (MAX_VOLUME, "+6"),
                (1.0, "0"),
                (10.0_f32.powf(-12.0 / 20.0), "-12"),
                (10.0_f32.powf(-24.0 / 20.0), "-24"),
                (10.0_f32.powf(-36.0 / 20.0), "-36"),
                (10.0_f32.powf(-48.0 / 20.0), "-48"),
                (0.0, "−∞"),
            ] {
                ui.painter().text(
                    Pos2::new(scale_x, y_for_gain(gain_at_tick)),
                    Align2::RIGHT_CENTER,
                    label,
                    theme::font_mono(8.0),
                    colors().faint,
                );
            }

            let fader_slot_rect = Rect::from_min_max(
                Pos2::new(fader_area.center().x - 16.0, fader_area.top()),
                Pos2::new(fader_area.center().x + 16.0, fader_area.bottom()),
            );
            let fader_resp = ui
                .interact(
                    fader_slot_rect,
                    ui.id().with(("mix_fader", node)),
                    Sense::click_and_drag(),
                )
                .on_hover_text(if auto_vol.is_some() {
                    "Volume automation is active (orange marker). Bypass Volume in AUTO for manual control."
                } else {
                    "Drag vertically for gain · Double-click for 0.0 dB"
                });

            if fader_resp.drag_started() {
                ui_state.checkpoint();
            }
            let new_gain = if fader_resp.double_clicked() {
                Some(1.0)
            } else if fader_resp.dragged() || fader_resp.clicked() {
                fader_resp.interact_pointer_pos().map(|pos| fader_gain((bot_y - pos.y) / span_y))
            } else {
                None
            };
            if let Some(new_gain) = new_gain && new_gain != *gain {
                if fader_resp.clicked() {
                    ui_state.checkpoint();
                }
                *gain = new_gain;
                values_changed = true;
            }

            let rail = Rect::from_min_max(
                Pos2::new(fader_slot_rect.center().x - 2.0, top_y),
                Pos2::new(fader_slot_rect.center().x + 2.0, bot_y),
            );
            ui.painter()
                .rect_filled(rail, CornerRadius::same(2), colors().line);

            let knob_y = y_for_gain(*gain);
            let filled_rail = Rect::from_min_max(
                Pos2::new(rail.left(), knob_y),
                Pos2::new(rail.right(), rail.bottom()),
            );
            ui.painter()
                .rect_filled(filled_rail, CornerRadius::same(2), accent.gamma_multiply(0.7));

            if let Some(av) = auto_vol {
                let ay = y_for_gain(av);
                ui.painter().line_segment(
                    [
                        Pos2::new(fader_slot_rect.center().x - 11.0, ay),
                        Pos2::new(fader_slot_rect.center().x + 11.0, ay),
                    ],
                    Stroke::new(2.0_f32, colors().amber),
                );
            }

            let thumb_rect = Rect::from_center_size(
                Pos2::new(fader_slot_rect.center().x, knob_y),
                Vec2::new(26.0, if fader_h > 250.0 { 32.0 } else { 15.0 }),
            );
            // The cap's central notch stays on the gain scale at every strip height.
            let hot = fader_resp.hovered() || fader_resp.dragged();
            let painter = ui.painter();
            painter.rect_filled(thumb_rect.translate(Vec2::new(0.0, 2.0)), 3, Color32::from_black_alpha(55));
            let rim = if hot { colors().accent } else { colors().secondary };
            painter.rect_filled(thumb_rect, 3, rim);
            let face = thumb_rect.shrink(1.0);
            painter.rect_filled(face, 2, if theme::is_light() { Color32::WHITE } else { Color32::from_rgb(211,216,226) });
            painter.hline(face.shrink(1.0).x_range(),face.top()+1.0,Stroke::new(1.0_f32,Color32::WHITE));
            let notch = Rect::from_center_size(thumb_rect.center(), Vec2::new(24.0, 4.0));
            painter.rect_filled(notch, 0, if theme::is_light() { colors().side } else { colors().navy });
            ui.painter().line_segment(
                [
                    Pos2::new(thumb_rect.left() + 4.0, thumb_rect.center().y),
                    Pos2::new(thumb_rect.right() - 4.0, thumb_rect.center().y),
                ],
                Stroke::new(1.5_f32, colors().accent),
            );

            // Stereo Meter Bars on Right of Fader
            let (peak_l, peak_r, has_telemetry) =
                mixer_channel_meter(node, &ui_state.project, audio);
            let m_x = fader_area.right() - 20.0;
            let meter_bounds = Rect::from_min_max(
                Pos2::new(m_x, top_y),
                Pos2::new(m_x + 15.0, bot_y),
            );
            for (idx, pk) in [peak_l, peak_r].into_iter().enumerate() {
                let bar_x = m_x + idx as f32 * 8.0;
                let bar_r = Rect::from_min_max(
                    Pos2::new(bar_x, top_y),
                    Pos2::new(bar_x + 6.0, bot_y),
                );
                ui.painter()
                    .rect_filled(bar_r, CornerRadius::same(2), colors().raised);
                if has_telemetry {
                    let h = fader_position(pk) * span_y;
                    if h > 1.0 {
                        let fill = Rect::from_min_max(
                            Pos2::new(bar_x, bot_y - h),
                            Pos2::new(bar_x + 6.0, bot_y),
                        );
                        let col = if pk > 0.9 {
                            colors().danger
                        } else if pk > 0.72 {
                            colors().amber
                        } else {
                            colors().green
                        };
                        ui.painter().rect_filled(fill, 1.0, col);
                        let mut tick = bot_y - 5.0;
                        while tick > fill.top() {
                            ui.painter().hline(fill.x_range(), tick, Stroke::new(1.0_f32, colors().side));
                            tick -= 5.0;
                        }
                    }
                }
            }
            if !has_telemetry {
                ui.painter().text(
                    meter_bounds.center(),
                    Align2::CENTER_CENTER,
                    "—",
                    theme::font_mono(8.5),
                    colors().faint,
                );
                ui.interact(
                    meter_bounds,
                    ui.id().with(("mix_meter_hint", node)),
                    Sense::hover(),
                )
                .on_hover_text(
                    "Channel meter is inactive while the audio engine is stopped. Arm or Monitor an Audio/Idea track to meter live input.",
                );
            }

            // 7. GAIN + Numeric dB Readout Pill (Image 2 style)
            let db_str = gain_label(*gain);
            let (gain_row, _) =
                ui.allocate_exact_size(Vec2::new(inner.width(), 22.0), Sense::hover());
            ui.painter().text(
                Pos2::new(gain_row.left(), gain_row.center().y),
                Align2::LEFT_CENTER,
                "GAIN",
                theme::font_semibold(9.5),
                colors().faint,
            );
            let db_pill = Rect::from_min_max(
                Pos2::new(gain_row.right() - 62.0, gain_row.top()),
                gain_row.max,
            );
            ui.painter()
                .rect_filled(db_pill, CornerRadius::same(6), colors().panel);
            ui.painter().rect_stroke(
                db_pill,
                CornerRadius::same(6),
                Stroke::new(1.0_f32, colors().line),
                StrokeKind::Inside,
            );
            ui.painter().text(
                db_pill.center(),
                Align2::CENTER_CENTER,
                db_str,
                theme::font_mono(10.0),
                colors().text,
            );

            // 8. Footer Output Routing ("— Master" / "— Stereo output")
            let (out_box, out_resp) =
                ui.allocate_exact_size(Vec2::new(inner.width(), 22.0), Sense::click());
            ui.painter().line_segment(
                [Pos2::new(out_box.left(), out_box.top()), Pos2::new(out_box.right(), out_box.top())],
                Stroke::new(1.0_f32, colors().raised),
            );
            let footer_txt = match output_info {
                Some((_, lbl)) => format!("→ {lbl}"),
                None => "→ Stereo output".to_string(),
            };
            ui.painter().with_clip_rect(out_box.shrink(2.0)).text(
                Pos2::new(out_box.center().x, out_box.center().y + 2.0),
                Align2::CENTER_CENTER,
                footer_txt,
                theme::font_semibold(10.0),
                if out_resp.hovered() { colors().accent } else { colors().muted },
            );

            if let Some((cur_dest, _)) = output_info {
                let route_pop = ui.make_persistent_id(("mix_route_pop", node));
                egui::Popup::menu(&out_resp).id(route_pop).show(|ui| {
                    let buses = ui_state.project.routing.buses.clone();
                    if ui
                        .selectable_label(cur_dest == RoutingDestination::Master, "Master")
                        .clicked()
                    {
                        set_node_output(ui_state, node, RoutingDestination::Master, actions);
                        ui.close();
                    }
                    for b in buses {
                        if node == MixerNode::Bus(b.id) {
                            continue;
                        }
                        let d = RoutingDestination::Bus(b.id);
                        if ui
                            .selectable_label(cur_dest == d, format!("Bus: {}", b.name))
                            .clicked()
                        {
                            set_node_output(ui_state, node, d, actions);
                            ui.close();
                        }
                    }
                    if ui
                        .selectable_label(cur_dest == RoutingDestination::None, "None")
                        .clicked()
                    {
                        set_node_output(ui_state, node, RoutingDestination::None, actions);
                        ui.close();
                    }
                });
            }
        },
    );

    // The inset controls end before the outer gutter. Advance to the actual channel edge.
    ui.advance_cursor_after_rect(card_rect);
    StripOutcome {
        clicked_strip,
        context_clicked,
        values_changed,
    }
}

fn strip_pill_btn(
    ui: &mut egui::Ui,
    w: f32,
    h: f32,
    label: &str,
    active: bool,
    active_col: Color32,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
    let bg = if active {
        active_col
    } else if resp.hovered() {
        colors().raised
    } else {
        colors().panel
    };
    let border = if active { active_col } else { colors().line };
    let fg = if active { colors().on_accent } else { colors().secondary };
    ui.painter().rect_filled(rect, CornerRadius::same(6), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(1.0_f32, border),
        StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        theme::font_semibold(10.5),
        fg,
    );
    resp
}

fn filter_segment(ui: &mut egui::Ui, label: &str, active: bool) -> egui::Response {
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), theme::font_semibold(11.0), colors().text);
    let w = (galley.size().x + 16.0).max(40.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 24.0), Sense::click());
    if active {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), colors().panel);
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(6),
            Stroke::new(1.0_f32, colors().line),
            StrokeKind::Inside,
        );
    } else if resp.hovered() {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(6),
            colors().raised,
        );
    }
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        theme::font_semibold(11.0),
        if active { colors().text } else { colors().secondary },
    );
    resp
}

fn dest_name(buses: &[MixerBus], dest: RoutingDestination) -> String {
    match dest {
        RoutingDestination::Master => "Master".into(),
        RoutingDestination::Bus(id) => buses
            .iter()
            .find(|b| b.id == id)
            .map(|b| b.name.clone())
            .unwrap_or_else(|| "Bus".into()),
        RoutingDestination::None => "None".into(),
    }
}

fn set_node_output(
    ui_state: &mut DawUi,
    node: MixerNode,
    dest: RoutingDestination,
    actions: &mut Vec<UiAction>,
) {
    ui_state.checkpoint();
    match node {
        MixerNode::Track(id) => {
            let _ = routing::set_track_output(&mut ui_state.project, id, dest);
        }
        MixerNode::Bus(id) => {
            let _ = routing::set_bus_output(&mut ui_state.project, id, dest);
        }
        MixerNode::Master => {}
    }
    ui_state.project_changed();
    actions.push(UiAction::ProjectChanged);
}
