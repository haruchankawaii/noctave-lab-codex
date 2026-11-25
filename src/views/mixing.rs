use crate::effects::{AudioEffect, EffectKind};
use crate::model::{AudioInputSource, Track, TrackKind};
use crate::synth::NativeInstrument;
use crate::phosphor::regular as icons;
use crate::routing::{self, MixerBus, MixerNode, RoutingDestination};
use crate::theme::{
    self, ACCENT_BLUE, ACCENT_CYAN, ACCENT_GREEN, ACCENT_PURPLE, BORDER_STRONG, BORDER_SUBTLE,
    NAVY_DARK, SURFACE_MUTED, SURFACE_SUBTLE, SURFACE_WHITE, TEXT_FAINT, TEXT_MUTED, TEXT_PRIMARY,
    TEXT_SECONDARY,
};
use crate::ui::{AssistantModal, AudioView, BottomTab, DawUi, MixFilter, UiAction};
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, Margin, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2,
};
use uuid::Uuid;

pub fn show(
    ui_state: &mut DawUi,
    ui: &mut egui::Ui,
    audio: &AudioView,
    actions: &mut Vec<UiAction>,
) {
    theme::main_card_frame()
        .inner_margin(Margin::ZERO)
        .show(ui, |ui| {
            // ── 1. Top Mixing Header Bar (46px) ──
            let w = ui.available_width();
            let (hdr_rect, _) = ui.allocate_exact_size(Vec2::new(w, 46.0), Sense::hover());
            ui.painter().rect_filled(
                hdr_rect,
                CornerRadius {
                    nw: 12,
                    ne: 12,
                    sw: 0,
                    se: 0,
                },
                SURFACE_WHITE,
            );
            ui.painter().line_segment(
                [hdr_rect.left_bottom(), hdr_rect.right_bottom()],
                Stroke::new(1.0_f32, BORDER_SUBTLE),
            );

            let track_count = ui_state
                .project
                .tracks
                .iter()
                .filter(|t| t.kind != TrackKind::Idea)
                .count();
            let bus_count = ui_state.project.routing.buses.len();
            let total_channels = track_count + bus_count + 1;

            ui.scope_builder(
                egui::UiBuilder::new().max_rect(hdr_rect.shrink2(Vec2::new(14.0, 8.0))),
                |ui| {
                    ui.horizontal(|ui| {
                        ui.set_height(30.0);
                        ui.spacing_mut().item_spacing.x = 10.0;

                        ui.label(theme::text_bold("Mixing", 14.5, TEXT_PRIMARY));

                        // "N channels" count badge
                        egui::Frame::NONE
                            .fill(SURFACE_SUBTLE)
                            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                            .corner_radius(CornerRadius::same(7))
                            .inner_margin(Margin::symmetric(8, 3))
                            .show(ui, |ui| {
                                ui.label(theme::text_semibold(
                                    format!("{total_channels} channels"),
                                    11.0,
                                    TEXT_MUTED,
                                ));
                            });

                        // Segmented Filter Switcher: All | Track | Bus
                        egui::Frame::NONE
                            .fill(SURFACE_SUBTLE)
                            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                            .corner_radius(CornerRadius::same(8))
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

                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;

                            let assist_resp = theme::primary_button(ui, "Mix assistant ▾", 30.0);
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
                },
            );

            // ── 2. Channel Strips Horizontal Scroll Area ──
            let pad = 12.0;
            egui::Frame::NONE
                .fill(SURFACE_SUBTLE)
                .inner_margin(Margin::same(pad as i8))
                .show(ui, |ui| {
                    egui::ScrollArea::horizontal()
                        .id_salt("mixing_strips_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 10.0;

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
                                        draw_track_strip(ui_state, ui, audio, actions, tid, idx + 1);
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
                                        draw_bus_strip(ui_state, ui, audio, actions, bid, idx + 1);
                                    }
                                }

                                // Always show Master Channel on the right
                                draw_master_strip(ui_state, ui, audio, actions);
                            });
                        });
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

struct StripEffectView {
    id: Uuid,
    label: String,
    enabled: bool,
}

fn summarize_effects(effects: &[AudioEffect]) -> Vec<StripEffectView> {
    effects
        .iter()
        .map(|fx| StripEffectView {
            id: fx.id,
            label: super::effect_short_name(fx),
            enabled: fx.enabled,
        })
        .collect()
}

fn draw_track_strip(
    ui_state: &mut DawUi,
    ui: &mut egui::Ui,
    audio: &AudioView,
    actions: &mut Vec<UiAction>,
    track_id: Uuid,
    slot_number: usize,
) {
    let Some(t) = ui_state.project.find_track(track_id) else {
        return;
    };
    let name = t.name.clone();
    let subtitle = track_subtitle(t);
    let icon = match t.kind {
        TrackKind::Midi => icons::PIANO_KEYS,
        TrackKind::Audio => icons::WAVEFORM,
        TrackKind::Idea => icons::SPARKLE,
    };
    let accent = match t.kind {
        TrackKind::Midi => ACCENT_PURPLE,
        TrackKind::Audio => ACCENT_CYAN,
        TrackKind::Idea => theme::ACCENT_AMBER,
    };
    let fx_views = summarize_effects(&t.effects);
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
        node,
        icon,
        &index_txt,
        &name,
        &subtitle,
        accent,
        selected,
        &fx_views,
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
            t.gain = gain.clamp(0.0, 2.0);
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
) {
    let Some(bus) = ui_state.project.routing.find_bus(bus_id) else {
        return;
    };
    let name = bus.name.clone();
    let fx_views = summarize_effects(&bus.effects);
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
        node,
        icons::SLIDERS_HORIZONTAL,
        &index_txt,
        &name,
        "Auxiliary bus",
        theme::ACCENT_AMBER,
        selected,
        &fx_views,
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
            b.gain = gain.clamp(0.0, 2.0);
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
    let fx_views = summarize_effects(&ui_state.project.master_effects);
    let mut gain = ui_state.project.master_gain;
    let mut pan = 0.0_f32;

    let res = draw_strip_shell(
        ui_state,
        ui,
        audio,
        actions,
        node,
        icons::SPEAKER_HIGH,
        "OUT",
        "Master",
        "Stereo output",
        NAVY_DARK,
        selected,
        &fx_views,
        &mut gain,
        &mut pan,
        None,
        None,
    );

    if res.clicked_strip {
        ui_state.selected_mixer_node = Some(node);
    }
    if res.values_changed {
        ui_state.project.master_gain = gain.clamp(0.0, 2.0);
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
    node: MixerNode,
    header_icon: &str,
    index_txt: &str,
    name: &str,
    subtitle: &str,
    accent: Color32,
    selected: bool,
    effects: &[StripEffectView],
    gain: &mut f32,
    pan: &mut f32,
    mute_solo: Option<(&mut bool, &mut bool)>,
    output_info: Option<(RoutingDestination, &str)>,
) -> StripOutcome {
    let mut clicked_strip = false;
    let mut values_changed = false;

    let strip_w = 144.0_f32;
    let strip_h = 414.0_f32;

    let (card_rect, card_resp) =
        ui.allocate_exact_size(Vec2::new(strip_w, strip_h), Sense::click());
    let mut context_clicked = card_resp.secondary_clicked();
    if card_resp.clicked() {
        clicked_strip = true;
    }

    let p = ui.painter().clone();
    p.rect_filled(card_rect, CornerRadius::same(10), SURFACE_WHITE);
    p.rect_stroke(
        card_rect,
        CornerRadius::same(10),
        Stroke::new(
            if selected { 1.5_f32 } else { 1.0_f32 },
            if selected { ACCENT_BLUE } else { BORDER_SUBTLE },
        ),
        StrokeKind::Inside,
    );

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
            ui.painter().rect_filled(
                ico_rect,
                CornerRadius::same(4),
                if selected {
                    theme::ACCENT_BLUE_SOFT
                } else {
                    SURFACE_SUBTLE
                },
            );
            ui.painter().rect_stroke(
                ico_rect,
                CornerRadius::same(4),
                Stroke::new(1.0_f32, if selected { ACCENT_BLUE } else { BORDER_SUBTLE }),
                StrokeKind::Inside,
            );
            ui.painter().text(
                ico_rect.center(),
                Align2::CENTER_CENTER,
                header_icon,
                theme::font_regular(10.0),
                if selected { ACCENT_BLUE } else { accent },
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
            ui.painter().rect_filled(badge_r, CornerRadius::same(4), if active { theme::ACCENT_BLUE_SOFT } else { theme::SURFACE_SUBTLE });
            ui.painter().rect_stroke(
                badge_r,
                CornerRadius::same(4),
                Stroke::new(1.0_f32, theme::ACCENT_BLUE_BORDER),
                StrokeKind::Inside,
            );
            ui.painter().text(
                badge_r.center(),
                Align2::CENTER_CENTER,
                "AUTO",
                theme::font_semibold(7.5),
                if active { ACCENT_BLUE } else { TEXT_FAINT },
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
                if selected { ACCENT_BLUE } else { TEXT_FAINT },
            );

            // 2. Title + Instrument/Source Subtitle
            let (title_r, title_resp) =
                ui.allocate_exact_size(Vec2::new(inner.width(), 31.0), Sense::click());
            context_clicked |= title_resp.secondary_clicked();
            if title_resp.clicked() {
                clicked_strip = true;
            }
            let tp = ui.painter().with_clip_rect(title_r);
            tp.text(
                Pos2::new(title_r.left(), title_r.top() + 8.0),
                Align2::LEFT_CENTER,
                name,
                theme::font_bold(12.5),
                TEXT_PRIMARY,
            );
            tp.text(
                Pos2::new(title_r.left(), title_r.top() + 23.0),
                Align2::LEFT_CENTER,
                subtitle,
                theme::font_regular(10.0),
                TEXT_MUTED,
            );

            // 3. Insert Slots Container (fixed 70px block so PAN/M/S/Fader align horizontally)
            let (ins_block, _) =
                ui.allocate_exact_size(Vec2::new(inner.width(), 72.0), Sense::hover());
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(ins_block)
                    .layout(egui::Layout::top_down(Align::Min)),
                |ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    for fx in effects.iter().take(2) {
                        let (slot_rect, slot_resp) = ui.allocate_exact_size(
                            Vec2::new(inner.width(), 21.0),
                            Sense::click(),
                        );
                        let bg = if slot_resp.hovered() {
                            theme::ACCENT_BLUE_SOFT
                        } else if fx.enabled {
                            SURFACE_SUBTLE
                        } else {
                            SURFACE_MUTED
                        };
                        ui.painter().rect_filled(slot_rect, CornerRadius::same(6), bg);
                        ui.painter().rect_stroke(
                            slot_rect,
                            CornerRadius::same(6),
                            Stroke::new(
                                1.0_f32,
                                if slot_resp.hovered() {
                                    ACCENT_BLUE
                                } else {
                                    BORDER_SUBTLE
                                },
                            ),
                            StrokeKind::Inside,
                        );
                        ui.painter().with_clip_rect(slot_rect.shrink(4.0)).text(
                            Pos2::new(slot_rect.left() + 8.0, slot_rect.center().y),
                            Align2::LEFT_CENTER,
                            &fx.label,
                            theme::font_semibold(10.5),
                            if fx.enabled { TEXT_PRIMARY } else { TEXT_MUTED },
                        );
                        if slot_resp.clicked() {
                            clicked_strip = true;
                            ui_state.select_effect(node, fx.id);
                            ui_state.bottom_tab = BottomTab::Efek;
                            ui_state.show_bottom_dock = true;
                        }
                        slot_resp.context_menu(|ui| {
                            if ui.button("Open in Effects Tab").clicked() {
                                ui_state.select_effect(node, fx.id);
                                ui_state.bottom_tab = BottomTab::Efek;
                                ui_state.show_bottom_dock = true;
                                ui.close();
                            }
                            if ui.button("Remove Effect").clicked() {
                                super::remove_effect(ui_state, node, fx.id, actions);
                                ui.close();
                            }
                        });
                    }

                    let add_lbl = if effects.len() > 2 {
                        format!("+ Insert ({})", effects.len())
                    } else {
                        "+ Insert".to_string()
                    };
                    let (add_rect, add_resp) =
                        ui.allocate_exact_size(Vec2::new(inner.width(), 21.0), Sense::click());
                    ui.painter().rect_filled(
                        add_rect,
                        CornerRadius::same(6),
                        if add_resp.hovered() {
                            SURFACE_MUTED
                        } else {
                            SURFACE_SUBTLE
                        },
                    );
                    ui.painter().rect_stroke(
                        add_rect,
                        CornerRadius::same(6),
                        Stroke::new(1.0_f32, BORDER_SUBTLE),
                        StrokeKind::Inside,
                    );
                    ui.painter().text(
                        add_rect.center(),
                        Align2::CENTER_CENTER,
                        add_lbl,
                        theme::font_regular(10.5),
                        TEXT_MUTED,
                    );
                    let pop_id = ui.make_persistent_id(("mix_add_fx", node));
                    if add_resp.clicked() {
                        clicked_strip = true;
                    }
                    egui::Popup::menu(&add_resp)
                        .id(pop_id)
                        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                        .show(|ui| {
                        ui.set_min_width(200.0);
                        egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                            ui.label(theme::text_semibold("Audio FX", 10.5, TEXT_MUTED));
                            for kind in EffectKind::ALL {
                                if ui
                                    .button(format!("{}  {}", super::effect_icon(kind), kind.name()))
                                    .clicked()
                                {
                                    super::add_native_effect(ui_state, node, kind, actions);
                                    ui.close();
                                }
                            }
                            let vst_fx: Vec<_> =
                                audio.plugins.iter().filter(|p| p.is_effect).collect();
                            if !vst_fx.is_empty() {
                                ui.separator();
                                ui.label(theme::text_semibold("VST3 FX", 10.5, TEXT_MUTED));
                                for plug in vst_fx {
                                    if ui
                                        .button(format!("{}  {}", icons::PLUG, plug.name))
                                        .clicked()
                                    {
                                        super::add_vst_effect(ui_state, node, plug, actions);
                                        ui.close();
                                    }
                                }
                            }
                        });
                    });
                },
            );

            // 4. Inline Single-Row PAN Control (Image 2 style: PAN ---o--- C)
            if let Some((muted, solo)) = mute_solo {
                let pan_lbl = if pan.abs() < 0.02 {
                    "C".to_string()
                } else if *pan < 0.0 {
                    format!("{:.0}L", pan.abs() * 50.0)
                } else {
                    format!("{:.0}R", pan.abs() * 50.0)
                };
                let (pan_row, _) =
                    ui.allocate_exact_size(Vec2::new(inner.width(), 18.0), Sense::hover());
                ui.painter().text(
                    Pos2::new(pan_row.left(), pan_row.center().y),
                    Align2::LEFT_CENTER,
                    "PAN",
                    theme::font_semibold(9.5),
                    TEXT_FAINT,
                );
                ui.painter().text(
                    Pos2::new(pan_row.right(), pan_row.center().y),
                    Align2::RIGHT_CENTER,
                    &pan_lbl,
                    theme::font_mono(9.5),
                    TEXT_MUTED,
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
                ui.painter().rect_filled(track, CornerRadius::same(1), BORDER_SUBTLE);
                let cx = slider_rect.center().x;
                let val_x = cx + (*pan) * (slider_rect.width() * 0.5 - 5.0);
                let knob_pos = Pos2::new(val_x, slider_rect.center().y);
                ui.painter().circle_filled(knob_pos, 5.0, SURFACE_WHITE);
                ui.painter().circle_stroke(
                    knob_pos,
                    5.0,
                    Stroke::new(
                        1.4_f32,
                        if pan_resp.hovered() || pan_resp.dragged() {
                            ACCENT_BLUE
                        } else {
                            Color32::from_rgb(56, 138, 214)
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

                // 5. Side-by-side M / S Buttons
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
                            Color32::from_rgb(245, 158, 11),
                        )
                        .clicked()
                        {
                            ui_state.checkpoint();
                            *muted = !*muted;
                            values_changed = true;
                        }
                        if strip_pill_btn(ui, bw, 23.0, "S", *solo, ACCENT_BLUE).clicked() {
                            ui_state.checkpoint();
                            *solo = !*solo;
                            values_changed = true;
                        }
                    },
                );
            } else {
                // Master strip PAN + M/S visual placeholder matching Image 2 spacing cleanly
                let (pan_row, _) =
                    ui.allocate_exact_size(Vec2::new(inner.width(), 18.0), Sense::hover());
                ui.painter().text(
                    Pos2::new(pan_row.left(), pan_row.center().y),
                    Align2::LEFT_CENTER,
                    "PAN",
                    theme::font_semibold(9.5),
                    TEXT_FAINT,
                );
                ui.painter().text(
                    Pos2::new(pan_row.right(), pan_row.center().y),
                    Align2::RIGHT_CENTER,
                    "C",
                    theme::font_mono(9.5),
                    TEXT_MUTED,
                );
                let slider_rect = Rect::from_min_max(
                    Pos2::new(pan_row.left() + 26.0, pan_row.top()),
                    Pos2::new(pan_row.right() - 24.0, pan_row.bottom()),
                );
                let track = Rect::from_min_size(
                    Pos2::new(slider_rect.left(), slider_rect.center().y - 1.5),
                    Vec2::new(slider_rect.width(), 3.0),
                );
                ui.painter().rect_filled(track, CornerRadius::same(1), BORDER_SUBTLE);
                ui.painter().circle_filled(slider_rect.center(), 5.0, SURFACE_WHITE);
                ui.painter().circle_stroke(
                    slider_rect.center(),
                    5.0,
                    Stroke::new(1.4_f32, Color32::from_rgb(56, 138, 214)),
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
                        let _ = strip_pill_btn(ui, bw, 23.0, "M", false, Color32::from_rgb(245, 158, 11));
                        let _ = strip_pill_btn(ui, bw, 23.0, "S", false, ACCENT_BLUE);
                    },
                );
            }

            // 6. Vertical Fader + dB Scale + Stereo Meter
            let fader_h = 154.0_f32;
            let (fader_area, _) =
                ui.allocate_exact_size(Vec2::new(inner.width(), fader_h), Sense::hover());

            let scale_x = fader_area.left() + 22.0;
            let top_y = fader_area.top() + 8.0;
            let bot_y = fader_area.bottom() - 8.0;
            let span_y = (bot_y - top_y).max(1.0);
            for (frac, lbl) in [
                (0.0_f32, "6"),
                (0.24, "0"),
                (0.45, "-12"),
                (0.62, "-24"),
                (0.77, "-36"),
                (0.90, "-48"),
                (1.00, "-∞"),
            ] {
                let yy = top_y + span_y * frac;
                ui.painter().text(
                    Pos2::new(scale_x, yy),
                    Align2::RIGHT_CENTER,
                    lbl,
                    theme::font_mono(8.0),
                    TEXT_FAINT,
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
                .on_hover_text("Drag vertically for gain · Double-click for 0.0 dB");

            let rail = Rect::from_min_max(
                Pos2::new(fader_slot_rect.center().x - 2.0, top_y),
                Pos2::new(fader_slot_rect.center().x + 2.0, bot_y),
            );
            ui.painter()
                .rect_filled(rail, CornerRadius::same(2), BORDER_SUBTLE);

            let norm_gain = (*gain / 2.0).clamp(0.0, 1.0);
            let knob_y = bot_y - norm_gain * span_y;
            let filled_rail = Rect::from_min_max(
                Pos2::new(rail.left(), knob_y),
                Pos2::new(rail.right(), rail.bottom()),
            );
            ui.painter()
                .rect_filled(filled_rail, CornerRadius::same(2), ACCENT_BLUE);

            if let Some(av) = auto_vol {
                let ay = bot_y - (av / 2.0).clamp(0.0, 1.0) * span_y;
                ui.painter().line_segment(
                    [
                        Pos2::new(fader_slot_rect.center().x - 11.0, ay),
                        Pos2::new(fader_slot_rect.center().x + 11.0, ay),
                    ],
                    Stroke::new(2.0_f32, Color32::from_rgb(245, 158, 11)),
                );
            }

            let thumb_rect = Rect::from_center_size(
                Pos2::new(fader_slot_rect.center().x, knob_y),
                Vec2::new(26.0, 11.0),
            );
            ui.painter()
                .rect_filled(thumb_rect, CornerRadius::same(4), SURFACE_WHITE);
            ui.painter().rect_stroke(
                thumb_rect,
                CornerRadius::same(4),
                Stroke::new(
                    1.2_f32,
                    if fader_resp.hovered() || fader_resp.dragged() {
                        ACCENT_BLUE
                    } else {
                        BORDER_STRONG
                    },
                ),
                StrokeKind::Inside,
            );
            ui.painter().line_segment(
                [
                    Pos2::new(thumb_rect.left() + 4.0, thumb_rect.center().y),
                    Pos2::new(thumb_rect.right() - 4.0, thumb_rect.center().y),
                ],
                Stroke::new(1.5_f32, ACCENT_BLUE),
            );

            if fader_resp.drag_started() {
                ui_state.checkpoint();
            }
            if fader_resp.double_clicked() {
                ui_state.checkpoint();
                *gain = 1.0;
                values_changed = true;
            } else if (fader_resp.dragged() || fader_resp.clicked())
                && let Some(pt) = fader_resp.interact_pointer_pos() {
                    let frac = ((bot_y - pt.y) / span_y).clamp(0.0, 1.0);
                    *gain = (frac * 2.0).clamp(0.0, 2.0);
                    values_changed = true;
                }

            // Stereo Meter Bars on Right of Fader
            let (peak_l, peak_r, has_telemetry) =
                mixer_channel_meter(node, &ui_state.project, audio);
            let m_x = fader_area.right() - 18.0;
            let meter_bounds = Rect::from_min_max(
                Pos2::new(m_x, top_y),
                Pos2::new(m_x + 10.0, bot_y),
            );
            for (idx, pk) in [peak_l, peak_r].into_iter().enumerate() {
                let bar_x = m_x + idx as f32 * 6.0;
                let bar_r = Rect::from_min_max(
                    Pos2::new(bar_x, top_y),
                    Pos2::new(bar_x + 4.0, bot_y),
                );
                ui.painter()
                    .rect_filled(bar_r, CornerRadius::same(2), SURFACE_SUBTLE);
                if has_telemetry {
                    let h = pk.clamp(0.0, 1.0) * span_y;
                    if h > 1.0 {
                        let fill = Rect::from_min_max(
                            Pos2::new(bar_x, bot_y - h),
                            Pos2::new(bar_x + 4.0, bot_y),
                        );
                        let col = if pk > 0.9 {
                            Color32::from_rgb(239, 68, 68)
                        } else if pk > 0.72 {
                            Color32::from_rgb(245, 158, 11)
                        } else {
                            ACCENT_GREEN
                        };
                        ui.painter().rect_filled(fill, CornerRadius::same(2), col);
                    }
                }
            }
            if !has_telemetry {
                ui.painter().text(
                    meter_bounds.center(),
                    Align2::CENTER_CENTER,
                    "—",
                    theme::font_mono(8.5),
                    TEXT_FAINT,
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
            let db_str = if *gain <= 0.0001 {
                "-∞ dB".to_string()
            } else {
                let db = 20.0 * gain.log10();
                if db.abs() < 0.05 {
                    "0.0 dB".to_string()
                } else {
                    format!("{db:+.1} dB")
                }
            };
            let (gain_row, _) =
                ui.allocate_exact_size(Vec2::new(inner.width(), 22.0), Sense::hover());
            ui.painter().text(
                Pos2::new(gain_row.left(), gain_row.center().y),
                Align2::LEFT_CENTER,
                "GAIN",
                theme::font_semibold(9.5),
                TEXT_FAINT,
            );
            let db_pill = Rect::from_min_max(
                Pos2::new(gain_row.right() - 62.0, gain_row.top()),
                gain_row.max,
            );
            ui.painter()
                .rect_filled(db_pill, CornerRadius::same(6), SURFACE_WHITE);
            ui.painter().rect_stroke(
                db_pill,
                CornerRadius::same(6),
                Stroke::new(1.0_f32, BORDER_SUBTLE),
                StrokeKind::Inside,
            );
            ui.painter().text(
                db_pill.center(),
                Align2::CENTER_CENTER,
                db_str,
                theme::font_mono(10.0),
                TEXT_PRIMARY,
            );

            // 8. Footer Output Routing ("— Master" / "— Stereo output")
            let (out_box, out_resp) =
                ui.allocate_exact_size(Vec2::new(inner.width(), 22.0), Sense::click());
            ui.painter().line_segment(
                [Pos2::new(out_box.left(), out_box.top()), Pos2::new(out_box.right(), out_box.top())],
                Stroke::new(1.0_f32, Color32::from_rgb(241, 245, 249)),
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
                if out_resp.hovered() { ACCENT_BLUE } else { TEXT_MUTED },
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
        SURFACE_MUTED
    } else {
        SURFACE_WHITE
    };
    let border = if active { active_col } else { BORDER_SUBTLE };
    let fg = if active { Color32::WHITE } else { TEXT_SECONDARY };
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
        .layout_no_wrap(label.to_string(), theme::font_semibold(11.0), TEXT_PRIMARY);
    let w = (galley.size().x + 16.0).max(40.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 24.0), Sense::click());
    if active {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), SURFACE_WHITE);
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(6),
            Stroke::new(1.0_f32, BORDER_SUBTLE),
            StrokeKind::Inside,
        );
    } else if resp.hovered() {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(6),
            Color32::from_rgba_unmultiplied(255, 255, 255, 160),
        );
    }
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        theme::font_semibold(11.0),
        if active { TEXT_PRIMARY } else { TEXT_SECONDARY },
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
