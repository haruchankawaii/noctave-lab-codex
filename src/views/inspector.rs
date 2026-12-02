use crate::effects::{AudioEffect, EffectKind, EffectSettings};
use crate::mix_assistant::MixLocks;
use crate::model::{AudioInputSource, TrackKind};
use crate::phosphor::regular as icons;
use crate::routing::{self, MixerBus, MixerNode, RoutingDestination, SendTap};
use crate::theme::{
    self, ACCENT_BLUE, ACCENT_BLUE_BORDER, ACCENT_BLUE_SOFT, ACCENT_GREEN, BORDER_SUBTLE,
    PLAYHEAD_RED, SURFACE_MUTED, SURFACE_SUBTLE, SURFACE_WHITE, TEXT_FAINT, TEXT_MUTED,
    TEXT_PRIMARY, TEXT_SECONDARY,
};
use crate::ui::{AssistantModal, AudioView, BottomTab, DawUi, KanalTab, UiAction};
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, Margin, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2,
};
use uuid::Uuid;

pub(super) fn preferred_width(ctx: &egui::Context) -> f32 {
    ctx.data(|d| d.get_temp::<f32>(egui::Id::new("inspector_panel_width")))
        .unwrap_or(252.0).clamp(180.0, 450.0)
}

pub fn show(
    ui_state: &mut DawUi,
    ctx: &egui::Context,
    audio: &AudioView,
    actions: &mut Vec<UiAction>,
    panel_w: f32,
) {
    let width_id = egui::Id::new("inspector_panel_width");

    let panel_resp = egui::SidePanel::right("inspector_panel")
        .exact_width(panel_w)
        .resizable(false)
        .frame(
            egui::Frame::NONE
                .fill(SURFACE_WHITE)
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                .inner_margin(Margin::symmetric(12, 12)),
        )
        .show(ctx, |ui| {
            let inner_w = (panel_w - 24.0).max(150.0);
            ui.set_width(inner_w);
            ui.set_max_width(inner_w);

            let node = super::active_mixer_node(ui_state);
            let header_tag = match node {
                MixerNode::Track(_) => "TRACK INSPECTOR",
                MixerNode::Bus(_) => "BUS INSPECTOR",
                MixerNode::Master => "MASTER CHANNEL",
            };

            // Top eyebrow + collapse icon
            ui.horizontal(|ui| {
                ui.label(theme::text_semibold(header_tag, 10.5, TEXT_FAINT));
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    let (r, resp) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
                    if resp.hovered() {
                        ui.painter()
                            .rect_filled(r, CornerRadius::same(6), SURFACE_MUTED);
                    }
                    ui.painter().text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        icons::SIDEBAR_SIMPLE,
                        theme::font_regular(13.5),
                        TEXT_MUTED,
                    );
                    if resp.on_hover_text("Collapse Inspector").clicked() {
                        ui_state.show_inspector = false;
                    }
                });
            });

            // Channel Name (inline editable for Track/Bus)
            match node {
                MixerNode::Track(id) => {
                    if let Some(tr) = ui_state.project.find_track_mut(id) {
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut tr.name)
                                .desired_width((inner_w - 4.0).max(80.0))
                                .frame(false)
                                .font(theme::font_bold(18.0))
                                .text_color(TEXT_PRIMARY),
                        );
                        if resp.changed() {
                            ui_state.project_changed();
                            actions.push(UiAction::ProjectChanged);
                        }
                    }
                }
                MixerNode::Bus(id) => {
                    if let Some(bus) = ui_state.project.routing.find_bus_mut(id) {
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut bus.name)
                                .desired_width((inner_w - 4.0).max(80.0))
                                .frame(false)
                                .font(theme::font_bold(18.0))
                                .text_color(TEXT_PRIMARY),
                        );
                        if resp.changed() {
                            ui_state.project_changed();
                            actions.push(UiAction::ProjectChanged);
                        }
                    }
                }
                MixerNode::Master => {
                    ui.label(theme::text_bold("Master Bus", 18.0, TEXT_PRIMARY));
                }
            }

            ui.add_space(6.0);

            // Underline tabs: Channel | Effects | Routing
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                for (tab, label) in [
                    (KanalTab::Kanal, "Channel"),
                    (KanalTab::Efek, "Effects"),
                    (KanalTab::Routing, "Routing"),
                ] {
                    if underline_tab(ui, label, ui_state.kanal_tab == tab).clicked() {
                        ui_state.kanal_tab = tab;
                    }
                }
            });
            let (sep_rect, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
            ui.painter().rect_filled(sep_rect, 0.0, BORDER_SUBTLE);

            ui.add_space(10.0);

            egui::ScrollArea::vertical()
                .id_salt("inspector_body_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| match ui_state.kanal_tab {
                    KanalTab::Kanal => show_channel_tab(ui_state, ui, audio, actions, node),
                    KanalTab::Efek => show_effects_tab(ui_state, ui, audio, actions, node),
                    KanalTab::Routing => show_routing_tab(ui_state, ui, actions, node),
                });
        });

    let panel_rect = panel_resp.response.rect;
    let handle_pos = Pos2::new(panel_rect.left() - 4.0, panel_rect.top());
    egui::Area::new(egui::Id::new("inspector_resize_handle_area"))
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
                    Stroke::new(2.0_f32, ACCENT_BLUE),
                );
            }
            if hresp.dragged()
                && let Some(pos) = ctx.input(|i| i.pointer.latest_pos()) {
                    let panel_w = (panel_rect.right() - pos.x).clamp(180.0, 450.0);
                    ctx.data_mut(|d| d.insert_temp(width_id, panel_w));
                    ctx.request_repaint();
                }
            if hresp.double_clicked() {
                ctx.data_mut(|d| d.insert_temp(width_id, 252.0_f32));
            }
        });
}

fn show_channel_tab(
    ui_state: &mut DawUi,
    ui: &mut egui::Ui,
    audio: &AudioView,
    actions: &mut Vec<UiAction>,
    node: MixerNode,
) {
    let w = ui.available_width();

    if let MixerNode::Track(track_id) = node {
        let Some(track) = ui_state.project.find_track(track_id).cloned() else {
            return;
        };

        // Track quick state bar (M / S / R / I + Freeze)
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(4.0, 6.0);
            if state_pill(ui, "M", track.muted, Color32::from_rgb(245, 158, 11)).clicked() {
                ui_state.checkpoint();
                if let Some(t) = ui_state.project.find_track_mut(track_id) {
                    t.muted = !t.muted;
                }
                ui_state.project_changed();
                actions.push(UiAction::ProjectChanged);
            }
            if state_pill(ui, "S", track.solo, ACCENT_BLUE).clicked() {
                ui_state.checkpoint();
                if let Some(t) = ui_state.project.find_track_mut(track_id) {
                    t.solo = !t.solo;
                }
                ui_state.project_changed();
                actions.push(UiAction::ProjectChanged);
            }
            if state_pill(ui, "R", track.armed, PLAYHEAD_RED).clicked() {
                ui_state.checkpoint();
                if let Some(t) = ui_state.project.find_track_mut(track_id) {
                    t.armed = !t.armed;
                }
                ui_state.project_changed();
                actions.push(UiAction::ProjectChanged);
            }
            if state_pill(ui, "I", track.monitor, ACCENT_BLUE).clicked() {
                ui_state.checkpoint();
                if let Some(t) = ui_state.project.find_track_mut(track_id) {
                    t.monitor = !t.monitor;
                }
                ui_state.project_changed();
                actions.push(UiAction::ProjectChanged);
            }

            let frozen_regions = ui_state.project.valid_region_caches(&track).len();
            let frozen = track.render_cache.is_some() || frozen_regions > 0;
            if frozen || track.has_instrument() {
                let (label, font, padding) = if track.render_cache.is_some() {
                    ("Frozen".to_owned(), theme::font_semibold(11.5), 20.0)
                } else if frozen {
                    (format!("Frozen ({frozen_regions})"), theme::font_semibold(11.5), 20.0)
                } else {
                    (format!("{} Freeze", icons::SNOWFLAKE), theme::font_semibold(12.0), 22.0)
                };
                let button_width = ui.painter().layout_no_wrap(label.clone(), font, TEXT_PRIMARY)
                    .size().x + padding;
                let remaining = ui.available_size_before_wrap().x;
                if remaining > button_width {
                    ui.add_space((remaining - button_width - ui.spacing().item_spacing.x).max(0.0));
                }
                let response = if frozen {
                    theme::active_pill_button(ui, &label, true, 22.0)
                } else {
                    theme::outline_button(ui, &label, 22.0)
                };
                if response.clicked() {
                    actions.push(if frozen {
                        UiAction::UnfreezeTrack { track: track_id }
                    } else {
                        UiAction::FreezeTrack { track: track_id }
                    });
                }
            }
        });

        ui.add_space(10.0);

        // Input / Instrument Dropdown
        if track.kind == TrackKind::Midi {
            ui.label(theme::text_semibold("Instrument", 11.5, TEXT_SECONDARY));
            ui.add_space(3.0);
            let inst_label = track
                .instrument_name()
                .unwrap_or("No Instrument")
                .to_string();
            let inst_resp = theme::dropdown_box(ui, &inst_label, w, 34.0);
            let inst_pop = ui.make_persistent_id(("insp_inst_menu", track_id));
            egui::Popup::menu(&inst_resp)
                .id(inst_pop)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| {
                ui.set_min_width(210.0);
                if track.has_instrument() {
                    if ui.button("Open Instrument in Dock").clicked() {
                        ui_state.prepare_instrument_track(track_id);
                        ui.close();
                    }
                    if track.plugin.is_some() && ui.button("Open VST3 Plug-in Window").clicked() {
                        actions.push(UiAction::OpenPluginEditor { track: track_id });
                        ui.close();
                    }
                    if ui.button("Remove Instrument").clicked() {
                        actions.push(UiAction::UnloadPlugin { track: track_id });
                        ui.close();
                    }
                    ui.separator();
                }
                ui.label(theme::text_semibold("Built-in Instruments", 10.5, TEXT_MUTED));
                if ui.button("Noctave Synth").clicked() {
                    actions.push(UiAction::LoadNativeSynth {
                        track: Some(track_id),
                        settings: Default::default(),
                    });
                    ui.close();
                }
                if ui.button("Noctave Drums").clicked() {
                    actions.push(UiAction::LoadNativeDrums {
                        track: Some(track_id),
                        settings: Box::default(),
                    });
                    ui.close();
                }
                let vst_insts: Vec<_> = audio.plugins.iter().filter(|p| !p.is_effect).collect();
                if !vst_insts.is_empty() {
                    ui.separator();
                    ui.label(theme::text_semibold("VST3 Instruments", 10.5, TEXT_MUTED));
                    egui::ScrollArea::vertical()
                        .max_height(220.0)
                        .show(ui, |ui| {
                            for p in vst_insts {
                                if ui.button(&p.name).clicked() {
                                    actions.push(UiAction::LoadPlugin {
                                        track: track_id,
                                        plugin: crate::model::PluginRef {
                                            path: p.path.clone(),
                                            class_id: p.class_id.clone(),
                                            name: p.name.clone(),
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
        } else {
            ui.label(theme::text_semibold("Audio Input", 11.5, TEXT_SECONDARY));
            ui.add_space(3.0);
            let cur_in = track.audio_input.unwrap_or_default();
            let in_resp = theme::dropdown_box(ui, input_label(cur_in), w, 34.0);
            let in_pop = ui.make_persistent_id(("insp_input_menu", track_id));
            egui::Popup::menu(&in_resp).id(in_pop).show(|ui| {
                for src in [
                    AudioInputSource::Mono1,
                    AudioInputSource::Mono2,
                    AudioInputSource::Stereo,
                ] {
                    if ui
                        .selectable_label(cur_in == src, input_label(src))
                        .clicked()
                    {
                        actions.push(UiAction::SetTrackInput {
                            track: track_id,
                            source: src,
                        });
                        ui.close();
                    }
                }
            });
        }

        ui.add_space(8.0);
    }

    // Output destination (Track or Bus)
    if matches!(node, MixerNode::Track(_) | MixerNode::Bus(_)) {
        ui.label(theme::text_semibold("Output", 11.5, TEXT_SECONDARY));
        ui.add_space(3.0);
        let current_out = ui_state
            .project
            .routing
            .output(node)
            .unwrap_or(RoutingDestination::Master);
        let out_str = destination_label(&ui_state.project.routing.buses, current_out);
        let out_resp = theme::dropdown_box(ui, &out_str, w, 34.0);
        let out_pop = ui.make_persistent_id(("insp_out_menu", node));
        egui::Popup::menu(&out_resp).id(out_pop).show(|ui| {
            let buses = ui_state.project.routing.buses.clone();
            if ui
                .selectable_label(current_out == RoutingDestination::Master, "Master")
                .clicked()
            {
                apply_output(ui_state, node, RoutingDestination::Master, actions);
                ui.close();
            }
            for b in buses {
                if node == MixerNode::Bus(b.id) {
                    continue;
                }
                let dest = RoutingDestination::Bus(b.id);
                if ui
                    .selectable_label(current_out == dest, format!("Bus: {}", b.name))
                    .clicked()
                {
                    apply_output(ui_state, node, dest, actions);
                    ui.close();
                }
            }
            if ui
                .selectable_label(current_out == RoutingDestination::None, "None (Sends Only)")
                .clicked()
            {
                apply_output(ui_state, node, RoutingDestination::None, actions);
                ui.close();
            }
        });

        ui.add_space(10.0);
    }

    // Signal Path summary card
    ui.label(theme::text_semibold("SIGNAL PATH", 10.5, TEXT_FAINT));
    ui.add_space(4.0);
    let fx_count = routing::effect_chain(&ui_state.project, node)
        .map_or(0, |c| c.len());
    let send_count = ui_state.project.routing.sends(node).len();
    egui::Frame::NONE
        .fill(SURFACE_SUBTLE)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                path_badge(
                    ui,
                    match node {
                        MixerNode::Track(id) => ui_state
                            .project
                            .find_track(id)
                            .and_then(|t| t.instrument_name())
                            .unwrap_or("Input"),
                        MixerNode::Bus(_) => "Bus Mix",
                        MixerNode::Master => "Master",
                    },
                    false,
                );
                path_badge(ui, &format!("{fx_count} FX"), true);
                if send_count > 0 {
                    path_badge(ui, &format!("{send_count} Sends"), true);
                }
                if node != MixerNode::Master {
                    let out_lbl = ui_state
                        .project
                        .routing
                        .output(node)
                        .map(|d| destination_label(&ui_state.project.routing.buses, d))
                        .unwrap_or_else(|| "Master".into());
                    path_badge(ui, &out_lbl, true);
                }
            });
        });

    ui.add_space(10.0);

    // Mix / Master Assistant Locks for Track & Master
    match node {
        MixerNode::Track(track_id) => {
            if let Some(mut locks) = ui_state.project.find_track(track_id).map(|t| t.mix_locks)
                && draw_mix_locks_section(ui, "ASSISTANT LOCKS", &mut locks)
            {
                ui_state.checkpoint();
                if let Some(t) = ui_state.project.find_track_mut(track_id) {
                    t.mix_locks = locks;
                }
                ui_state.project_changed();
                actions.push(UiAction::ProjectChanged);
            }
            ui.add_space(10.0);
        }
        MixerNode::Master => {
            let mut locks = ui_state.project.master_mix_locks;
            if draw_mix_locks_section(ui, "MASTER ASSISTANT LOCKS", &mut locks) {
                ui_state.checkpoint();
                ui_state.project.master_mix_locks = locks;
                ui_state.project_changed();
                actions.push(UiAction::ProjectChanged);
            }
            ui.add_space(6.0);
            if theme::outline_button(ui, "Open Master Assistant", 28.0).clicked() {
                ui_state.assistant_modal = AssistantModal::Master;
            }
            ui.add_space(10.0);
        }
        MixerNode::Bus(_) => {}
    }

    // Sends Header + Quick Add Send
    if node != MixerNode::Master {
        ui.horizontal(|ui| {
            ui.label(theme::text_semibold("SENDS", 10.5, TEXT_FAINT));
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                let add_send_id = ui.make_persistent_id(("insp_add_send", node));
                let add_send_resp = theme::outline_button(ui, "+ Send", 22.0);
                egui::Popup::menu(&add_send_resp).id(add_send_id).show(|ui| {
                    let buses = ui_state.project.routing.buses.clone();
                    if buses.is_empty() {
                        if ui.button("+ Create Bus & Send").clicked() {
                            ui_state.checkpoint();
                            let count = ui_state.project.routing.buses.len() + 1;
                            if let Ok(bus_id) = routing::add_bus(
                                &mut ui_state.project,
                                format!("Bus {count}"),
                            ) {
                                let _ = routing::add_send(&mut ui_state.project, node, bus_id);
                                ui_state.project_changed();
                                actions.push(UiAction::ProjectChanged);
                            }
                            ui.close();
                        }
                    } else {
                        for b in buses {
                            if node == MixerNode::Bus(b.id) {
                                continue;
                            }
                            if ui.button(format!("Send to {}", b.name)).clicked() {
                                ui_state.checkpoint();
                                let _ = routing::add_send(&mut ui_state.project, node, b.id);
                                ui_state.project_changed();
                                actions.push(UiAction::ProjectChanged);
                                ui.close();
                            }
                        }
                    }
                });
            });
        });
        ui.add_space(4.0);

        let sends = ui_state.project.routing.sends(node).to_vec();
        for s in sends {
            let bus_name = ui_state
                .project
                .routing
                .find_bus(s.bus)
                .map(|b| b.name.clone())
                .unwrap_or_else(|| "Bus".into());
            ui.horizontal(|ui| {
                ui.label(theme::text_semibold(&bus_name, 11.5, TEXT_PRIMARY));
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if ui.small_button("×").on_hover_text("Remove send").clicked() {
                        ui_state.checkpoint();
                        let _ = routing::remove_send(&mut ui_state.project, node, s.id);
                        ui_state.project_changed();
                        actions.push(UiAction::ProjectChanged);
                    }
                    let mut g = s.gain;
                    if ui
                        .add(
                            egui::DragValue::new(&mut g)
                                .range(0.0..=1.5)
                                .speed(0.01)
                                .fixed_decimals(2),
                        )
                        .changed()
                    {
                        ui_state.checkpoint();
                        set_send_gain(&mut ui_state.project, node, s.id, g);
                        ui_state.project_changed();
                        actions.push(UiAction::ProjectChanged);
                    }
                });
            });
        }
        ui.add_space(8.0);
    }

    // INSERT EFFECTS Header + Rows + Open Effects + Dashed Add Effect
    let effects: Vec<AudioEffect> = routing::effect_chain(&ui_state.project, node)
        .unwrap_or(&[])
        .to_vec();

    ui.horizontal(|ui| {
        ui.label(theme::text_semibold("INSERT EFFECTS", 10.5, TEXT_FAINT));
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            ui.label(theme::text_mono(
                format!("{}", effects.len()),
                10.5,
                TEXT_MUTED,
            ));
        });
    });
    ui.add_space(6.0);

    for fx in &effects {
        insert_effect_row(ui_state, ui, actions, node, fx);
        ui.add_space(5.0);
    }

    ui.add_space(4.0);
    if theme::primary_button(ui, "Open Effects", 38.0).clicked() {
        ui_state.selected_mixer_node = Some(node);
        ui_state.bottom_tab = BottomTab::Efek;
        ui_state.show_bottom_dock = true;
    }

    ui.add_space(6.0);
    let add_resp = theme::dashed_add_button(ui, "Add effect", w, 38.0);
    let add_id = ui.make_persistent_id(("insp_add_fx_btn", node));
    add_effect_popup(ui_state, &add_resp, add_id, audio, actions, node);
}

fn draw_mix_locks_section(ui: &mut egui::Ui, heading: &str, locks: &mut MixLocks) -> bool {
    let mut changed = false;
    ui.label(theme::text_semibold(heading, 10.5, TEXT_FAINT));
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        for (lbl, val) in [
            ("Gain", &mut locks.gain),
            ("EQ", &mut locks.eq),
            ("Comp", &mut locks.compression),
            ("Pan", &mut locks.pan),
        ] {
            changed |= ui.checkbox(val, lbl).changed();
        }
    });
    changed
}

fn show_effects_tab(
    ui_state: &mut DawUi,
    ui: &mut egui::Ui,
    audio: &AudioView,
    actions: &mut Vec<UiAction>,
    node: MixerNode,
) {
    let w = ui.available_width();
    let effects: Vec<AudioEffect> = routing::effect_chain(&ui_state.project, node)
        .unwrap_or(&[])
        .to_vec();

    if effects.is_empty() {
        ui.label(theme::text_regular(
            "No insert effects on this channel.",
            12.0,
            TEXT_MUTED,
        ));
    } else {
        for fx in &effects {
            insert_effect_row(ui_state, ui, actions, node, fx);
            ui.add_space(5.0);
        }
    }

    ui.add_space(8.0);
    if theme::primary_button(ui, "Open Effects Rack", 36.0).clicked() {
        ui_state.selected_mixer_node = Some(node);
        ui_state.bottom_tab = BottomTab::Efek;
        ui_state.show_bottom_dock = true;
    }
    ui.add_space(6.0);
    let add_resp = theme::dashed_add_button(ui, "Add effect", w, 38.0);
    let add_id = ui.make_persistent_id(("insp_fx_tab_add", node));
    add_effect_popup(ui_state, &add_resp, add_id, audio, actions, node);
}

fn show_routing_tab(
    ui_state: &mut DawUi,
    ui: &mut egui::Ui,
    actions: &mut Vec<UiAction>,
    node: MixerNode,
) {
    let w = ui.available_width();
    if matches!(node, MixerNode::Track(_) | MixerNode::Bus(_)) {
        ui.label(theme::text_semibold("Output Bus", 11.5, TEXT_SECONDARY));
        ui.add_space(4.0);
        let current_out = ui_state
            .project
            .routing
            .output(node)
            .unwrap_or(RoutingDestination::Master);
        let out_str = destination_label(&ui_state.project.routing.buses, current_out);
        let out_resp = theme::dropdown_box(ui, &out_str, w, 34.0);
        let pop_id = ui.make_persistent_id(("insp_route_out", node));
        egui::Popup::menu(&out_resp).id(pop_id).show(|ui| {
            let buses = ui_state.project.routing.buses.clone();
            if ui
                .selectable_label(current_out == RoutingDestination::Master, "Master")
                .clicked()
            {
                apply_output(ui_state, node, RoutingDestination::Master, actions);
                ui.close();
            }
            for b in buses {
                if node == MixerNode::Bus(b.id) {
                    continue;
                }
                let dest = RoutingDestination::Bus(b.id);
                if ui
                    .selectable_label(current_out == dest, format!("Bus: {}", b.name))
                    .clicked()
                {
                    apply_output(ui_state, node, dest, actions);
                    ui.close();
                }
            }
            if ui
                .selectable_label(current_out == RoutingDestination::None, "None (Sends Only)")
                .clicked()
            {
                apply_output(ui_state, node, RoutingDestination::None, actions);
                ui.close();
            }
        });
    } else {
        ui.label(theme::text_regular(
            "Master outputs directly to Audio Hardware.",
            12.0,
            TEXT_MUTED,
        ));
    }

    if node != MixerNode::Master {
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.label(theme::text_semibold("SENDS & TAPS", 10.5, TEXT_FAINT));
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if theme::outline_button(ui, "+ New Bus", 22.0).clicked() {
                    ui_state.checkpoint();
                    let idx = ui_state.project.routing.buses.len() + 1;
                    if let Ok(bus_id) =
                        routing::add_bus(&mut ui_state.project, format!("Bus {idx}"))
                    {
                        let _ = routing::add_send(&mut ui_state.project, node, bus_id);
                        ui_state.project_changed();
                        actions.push(UiAction::ProjectChanged);
                    }
                }
            });
        });
        ui.add_space(6.0);
        let sends = ui_state.project.routing.sends(node).to_vec();
        if sends.is_empty() {
            ui.label(theme::text_regular(
                "No active sends from this channel.",
                11.5,
                TEXT_MUTED,
            ));
        } else {
            for s in sends {
                let bus_name = ui_state
                    .project
                    .routing
                    .find_bus(s.bus)
                    .map(|b| b.name.clone())
                    .unwrap_or_else(|| "Bus".into());
                egui::Frame::NONE
                    .fill(SURFACE_SUBTLE)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(theme::text_semibold(&bus_name, 12.0, TEXT_PRIMARY));
                            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                if ui.small_button("Remove").clicked() {
                                    ui_state.checkpoint();
                                    let _ = routing::remove_send(&mut ui_state.project, node, s.id);
                                    ui_state.project_changed();
                                    actions.push(UiAction::ProjectChanged);
                                }
                                let tap_lbl = match s.tap {
                                    SendTap::PreFader => "Pre",
                                    SendTap::PostFader => "Post",
                                };
                                if theme::active_pill_button(
                                    ui,
                                    tap_lbl,
                                    s.tap == SendTap::PreFader,
                                    20.0,
                                )
                                .clicked()
                                {
                                    ui_state.checkpoint();
                                    toggle_send_tap(&mut ui_state.project, node, s.id);
                                    ui_state.project_changed();
                                    actions.push(UiAction::ProjectChanged);
                                }
                            });
                        });
                        let mut g = s.gain;
                        if ui
                            .add(egui::Slider::new(&mut g, 0.0..=1.5).text("Level"))
                            .changed()
                        {
                            ui_state.checkpoint();
                            set_send_gain(&mut ui_state.project, node, s.id, g);
                            ui_state.project_changed();
                            actions.push(UiAction::ProjectChanged);
                        }
                    });
                ui.add_space(4.0);
            }
        }
    }

    ui.add_space(12.0);
    ui.label(theme::text_semibold("SIDECHAIN ROUTES", 10.5, TEXT_FAINT));
    ui.add_space(6.0);
    let sidechains: Vec<routing::SidechainRoute> = ui_state
        .project
        .routing
        .sidechains
        .iter()
        .filter(|r| r.source == node || r.target.node == node)
        .cloned()
        .collect();
    if sidechains.is_empty() {
        ui.label(theme::text_regular(
            "No active sidechain routes connected to this channel.",
            11.5,
            TEXT_MUTED,
        ));
    } else {
        for sc in sidechains {
            let src_name = super::mixer_node_label(&ui_state.project, sc.source);
            let dst_name = super::mixer_node_label(&ui_state.project, sc.target.node);
            let fx_name = match sc.target.node {
                MixerNode::Track(id) => ui_state
                    .project
                    .find_track(id)
                    .and_then(|t| t.effects.iter().find(|e| e.id == sc.target.effect))
                    .map(super::effect_short_name)
                    .unwrap_or_else(|| "Effect".to_string()),
                MixerNode::Bus(id) => ui_state
                    .project
                    .routing
                    .find_bus(id)
                    .and_then(|b| b.effects.iter().find(|e| e.id == sc.target.effect))
                    .map(super::effect_short_name)
                    .unwrap_or_else(|| "Effect".to_string()),
                MixerNode::Master => ui_state
                    .project
                    .master_effects
                    .iter()
                    .find(|e| e.id == sc.target.effect)
                    .map(super::effect_short_name)
                    .unwrap_or_else(|| "Effect".to_string()),
            };
            egui::Frame::NONE
                .fill(SURFACE_SUBTLE)
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(8))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(theme::text_semibold(
                            format!("{src_name} -> {dst_name} ({fx_name})"),
                            11.5,
                            TEXT_PRIMARY,
                        ));
                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            if ui.small_button("Remove").clicked() {
                                ui_state.checkpoint();
                                let _ = routing::remove_sidechain(&mut ui_state.project, sc.id);
                                ui_state.project_changed();
                                actions.push(UiAction::ProjectChanged);
                            }
                        });
                    });
                });
            ui.add_space(4.0);
        }
    }
}

fn insert_effect_row(
    ui_state: &mut DawUi,
    ui: &mut egui::Ui,
    actions: &mut Vec<UiAction>,
    node: MixerNode,
    fx: &AudioEffect,
) {
    let w = ui.available_width();
    let (rect, row_resp) = ui.allocate_exact_size(Vec2::new(w, 34.0), Sense::click());
    let selected = ui_state
        .selected_effect
        .is_some_and(|e| e.node == node && e.effect == fx.id);
    let bg = if selected {
        ACCENT_BLUE_SOFT
    } else if row_resp.hovered() {
        SURFACE_SUBTLE
    } else {
        SURFACE_WHITE
    };
    let border = if selected {
        ACCENT_BLUE_BORDER
    } else {
        BORDER_SUBTLE
    };
    ui.painter().rect_filled(rect, CornerRadius::same(8), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0_f32, border),
        StrokeKind::Inside,
    );

    // Power / Bypass dot hit rect
    let dot_rect = Rect::from_min_size(
        Pos2::new(rect.left() + 6.0, rect.center().y - 10.0),
        Vec2::splat(20.0),
    );
    let dot_resp = ui
        .interact(dot_rect, ui.id().with(("fx_pwr", fx.id)), Sense::click())
        .on_hover_text("Toggle effect bypass");
    ui.painter().circle_filled(
        dot_rect.center(),
        4.0,
        if fx.enabled {
            ACCENT_GREEN
        } else {
            TEXT_FAINT
        },
    );

    // Delete hit rect
    let del_rect = Rect::from_min_size(
        Pos2::new(rect.right() - 24.0, rect.center().y - 10.0),
        Vec2::splat(20.0),
    );
    let del_resp = ui
        .interact(del_rect, ui.id().with(("fx_del", fx.id)), Sense::click())
        .on_hover_text("Remove effect");
    ui.painter().text(
        del_rect.center(),
        Align2::CENTER_CENTER,
        icons::X,
        theme::font_regular(11.0),
        if del_resp.hovered() {
            PLAYHEAD_RED
        } else {
            TEXT_MUTED
        },
    );

    let text_clip = Rect::from_min_max(
        Pos2::new(dot_rect.right() + 4.0, rect.top()),
        Pos2::new(del_rect.left() - 2.0, rect.bottom()),
    );
    ui.painter().with_clip_rect(text_clip).text(
        Pos2::new(dot_rect.right() + 4.0, rect.center().y),
        Align2::LEFT_CENTER,
        super::effect_short_name(fx),
        theme::font_semibold(12.0),
        if fx.enabled { TEXT_PRIMARY } else { TEXT_MUTED },
    );

    if dot_resp.clicked() {
        ui_state.checkpoint();
        toggle_effect_enabled(&mut ui_state.project, node, fx.id);
        ui_state.project_changed();
        actions.push(UiAction::ProjectChanged);
    } else if del_resp.clicked() {
        super::remove_effect(ui_state, node, fx.id, actions);
    } else if row_resp.clicked() {
        ui_state.select_effect(node, fx.id);
        ui_state.bottom_tab = BottomTab::Efek;
        ui_state.show_bottom_dock = true;
        if matches!(fx.settings, EffectSettings::Vst3 { .. }) {
            actions.push(UiAction::OpenEffectEditor {
                target: node,
                effect: fx.id,
            });
        }
    }
}

fn add_effect_popup(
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
        ui.set_min_width(210.0);
        ui.label(theme::text_semibold("Built-in Audio FX", 10.5, TEXT_MUTED));
        egui::ScrollArea::vertical()
            .max_height(260.0)
            .show(ui, |ui| {
                for kind in EffectKind::ALL {
                    if ui.button(kind.name()).clicked() {
                        super::add_native_effect(ui_state, node, kind, actions);
                        ui.close();
                    }
                }
                let vst_fx: Vec<_> = audio.plugins.iter().filter(|p| p.is_effect).collect();
                if !vst_fx.is_empty() {
                    ui.separator();
                    ui.label(theme::text_semibold("VST3 Effects", 10.5, TEXT_MUTED));
                    for p in vst_fx {
                        if ui.button(&p.name).clicked() {
                            super::add_vst_effect(ui_state, node, p, actions);
                            ui.close();
                        }
                    }
                }
            });
    });
}

fn underline_tab(ui: &mut egui::Ui, label: &str, active: bool) -> egui::Response {
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), theme::font_semibold(12.0), TEXT_PRIMARY);
    let w = galley.size().x + 4.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 26.0), Sense::click());
    let fg = if active {
        ACCENT_BLUE
    } else if resp.hovered() {
        TEXT_PRIMARY
    } else {
        TEXT_MUTED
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
            Stroke::new(2.0_f32, ACCENT_BLUE),
        );
    }
    resp
}

fn state_pill(ui: &mut egui::Ui, label: &str, active: bool, active_bg: Color32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
    let bg = if active {
        active_bg
    } else if resp.hovered() {
        SURFACE_MUTED
    } else {
        SURFACE_WHITE
    };
    let border = if active { active_bg } else { BORDER_SUBTLE };
    let fg = if active {
        Color32::WHITE
    } else {
        TEXT_SECONDARY
    };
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

fn path_badge(ui: &mut egui::Ui, text: &str, linked: bool) {
    let label = ui.painter().layout_no_wrap(text.to_owned(), theme::font_semibold(10.5), TEXT_PRIMARY);
    let arrow = linked.then(|| {
        ui.painter().layout_no_wrap("->".to_owned(), theme::font_regular(10.5), TEXT_FAINT)
    });
    let arrow_width = arrow.as_ref().map_or(0.0, |g| g.size().x + ui.spacing().item_spacing.x);
    let width = (arrow_width + label.size().x + 14.0).min(ui.max_rect().width());
    let (group, resp) = ui.allocate_exact_size(Vec2::new(width, label.size().y + 6.0), Sense::hover());
    let painter = ui.painter();
    if let Some(arrow) = arrow {
        painter.galley(
            Pos2::new(group.left(), group.center().y - arrow.size().y * 0.5),
            arrow,
            TEXT_FAINT,
        );
    }
    let badge = Rect::from_min_max(Pos2::new(group.left() + arrow_width, group.top()), group.max);
    painter.rect_filled(badge, CornerRadius::same(6), SURFACE_WHITE);
    painter.rect_stroke(badge, CornerRadius::same(6), Stroke::new(1.0_f32, BORDER_SUBTLE), StrokeKind::Inside);
    let mut job = label.job.as_ref().clone();
    job.wrap = egui::text::TextWrapping::truncate_at_width((badge.width() - 14.0).max(0.0));
    let caption = painter.layout_job(job);
    if caption.elided {
        resp.on_hover_text(text);
    }
    painter.galley(
        Pos2::new(badge.left() + 7.0, badge.center().y - caption.size().y * 0.5),
        caption,
        TEXT_PRIMARY,
    );
}

fn input_label(src: AudioInputSource) -> &'static str {
    match src {
        AudioInputSource::Mono1 => "Mono 1",
        AudioInputSource::Mono2 => "Mono 2",
        AudioInputSource::Stereo => "Stereo 1/2",
    }
}

fn destination_label(buses: &[MixerBus], dest: RoutingDestination) -> String {
    match dest {
        RoutingDestination::Master => "Master".into(),
        RoutingDestination::Bus(id) => buses
            .iter()
            .find(|b| b.id == id)
            .map(|b| format!("Bus: {}", b.name))
            .unwrap_or_else(|| "Bus".into()),
        RoutingDestination::None => "None".into(),
    }
}

fn apply_output(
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

fn toggle_effect_enabled(project: &mut crate::model::Project, node: MixerNode, effect_id: Uuid) {
    match node {
        MixerNode::Track(id) => {
            if let Some(t) = project.find_track_mut(id)
                && let Some(fx) = t.effects.iter_mut().find(|e| e.id == effect_id) {
                    fx.enabled = !fx.enabled;
                }
        }
        MixerNode::Bus(id) => {
            if let Some(b) = project.routing.find_bus_mut(id)
                && let Some(fx) = b.effects.iter_mut().find(|e| e.id == effect_id) {
                    fx.enabled = !fx.enabled;
                }
        }
        MixerNode::Master => {
            if let Some(fx) = project.master_effects.iter_mut().find(|e| e.id == effect_id) {
                fx.enabled = !fx.enabled;
            }
        }
    }
}

fn set_send_gain(project: &mut crate::model::Project, node: MixerNode, send_id: Uuid, gain: f32) {
    match node {
        MixerNode::Track(id) => {
            if let Some(s) = project
                .routing
                .track_route_mut_or_default(id)
                .sends
                .iter_mut()
                .find(|s| s.id == send_id)
            {
                s.gain = gain;
            }
        }
        MixerNode::Bus(id) => {
            if let Some(b) = project.routing.find_bus_mut(id)
                && let Some(s) = b.sends.iter_mut().find(|s| s.id == send_id) {
                    s.gain = gain;
                }
        }
        MixerNode::Master => {}
    }
}

fn toggle_send_tap(project: &mut crate::model::Project, node: MixerNode, send_id: Uuid) {
    let toggle = |s: &mut crate::routing::MixerSend| {
        s.tap = match s.tap {
            SendTap::PreFader => SendTap::PostFader,
            SendTap::PostFader => SendTap::PreFader,
        };
    };
    match node {
        MixerNode::Track(id) => {
            if let Some(s) = project
                .routing
                .track_route_mut_or_default(id)
                .sends
                .iter_mut()
                .find(|s| s.id == send_id)
            {
                toggle(s);
            }
        }
        MixerNode::Bus(id) => {
            if let Some(b) = project.routing.find_bus_mut(id)
                && let Some(s) = b.sends.iter_mut().find(|s| s.id == send_id) {
                    toggle(s);
                }
        }
        MixerNode::Master => {}
    }
}
