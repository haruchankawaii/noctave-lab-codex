use crate::audio::{AudioBackend, InputChannel, InputMode};
use crate::cache::{CacheGranularity, CacheStorage};
use crate::chord_map::{
    ChordFamily, ChordFunction, GraphOptions, MapStyle, build_graph, voice_chord_for_style,
};
use crate::harmony::{ChordData, TonalMode, pitch_class_name};
use crate::model::{Clip, ClipContent, HarmonyEvent, Note, TrackKind};
use crate::phosphor;
use crate::theme::{self, ACCENT_AMBER, ACCENT_BLUE, ACCENT_GREEN};
use crate::tuner::{self, TunerPreset, TunerSource, TunerState};
use crate::ui::{
    AssistantModal, AudioView, DawUi, UiAction, UiSeparationStatus, UiTranscriptionStatus,
};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, Margin, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2,
};
use uuid::Uuid;

pub fn show(
    ui_state: &mut DawUi,
    ctx: &egui::Context,
    audio: &AudioView,
    actions: &mut Vec<UiAction>,
) {
    if ui_state.audio_settings_open {
        show_audio_settings_modal(ui_state, ctx, audio, actions);
    }
    if ui_state.tuner_open {
        show_tuner_modal(ui_state, ctx, audio, actions);
    }
    if let Some(draft) = ui_state.tempo_fit_dialog.take() {
        show_tempo_fit_modal(ui_state, ctx, audio, actions, draft);
    }
    super::tempo_detect::show(ui_state, ctx, audio, actions);
    if ui_state.chord_map.open {
        show_chord_map_modal(ui_state, ctx, audio, actions);
    }
    if ui_state.separation_dialog.open {
        show_separation_modal(ui_state, ctx, audio, actions);
    }
    if ui_state.transcription_dialog.open {
        show_transcription_modal(ui_state, ctx, audio, actions);
    }
    if ui_state.assistant_modal != AssistantModal::None {
        super::assistant::show(ui_state, ctx, audio, actions);
    }
    if ui_state.cache_open {
        show_cache_modal(ui_state, ctx, audio, actions);
    }
    if ui_state.help_open {
        show_help_modal(ui_state, ctx);
    }
}

fn show_audio_settings_modal(
    ui_state: &mut DawUi,
    ctx: &egui::Context,
    audio: &AudioView,
    actions: &mut Vec<UiAction>,
) {
    ui_state.sync_audio_draft(audio);
    let mut open = ui_state.audio_settings_open;

    egui::Window::new(format!("{} Audio & MIDI Settings", phosphor::regular::GEAR))
        .open(&mut open)
        .default_width(540.0)
        .resizable(false)
        .frame(theme::main_card_frame().inner_margin(Margin::same(16)))
        .show(ctx, |ui| {
            // Backend selection
            ui.horizontal(|ui| {
                ui.label(theme::text_semibold("Audio Backend:", 12.0, theme::TEXT_PRIMARY));
                for (b, lbl) in [
                    (AudioBackend::System, "Windows / System"),
                    (AudioBackend::Asio, "ASIO Pro"),
                ] {
                    if theme::active_pill_button(ui, lbl, ui_state.audio_draft.backend == b, 28.0)
                        .clicked()
                    {
                        ui_state.audio_draft.backend = b;
                        actions.push(UiAction::BrowseAudioBackend(b));
                    }
                }
                if ui_state.audio_draft.backend == AudioBackend::Asio
                    && theme::outline_button(ui, "ASIO Panel", 28.0).clicked() {
                        actions.push(UiAction::OpenAudioControlPanel);
                    }
            });

            ui.add_space(8.0);
            egui::Grid::new("audio_cfg_grid")
                .num_columns(2)
                .spacing([12.0, 8.0])
                .show(ui, |ui| {
                    ui.label(theme::text_regular("Input Device:", 12.0, theme::TEXT_SECONDARY));
                    let in_label = ui_state
                        .audio_draft
                        .input_device
                        .clone()
                        .unwrap_or_else(|| audio.input_device.clone());
                    egui::ComboBox::from_id_salt("audio_in_dev_cb")
                        .width(290.0)
                        .selected_text(if in_label.is_empty() { "Default" } else { &in_label })
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_label(ui_state.audio_draft.input_device.is_none(), "Default")
                                .clicked()
                            {
                                ui_state.audio_draft.input_device = None;
                            }
                            for dev in &audio.input_devices {
                                if ui
                                    .selectable_label(
                                        ui_state.audio_draft.input_device.as_deref() == Some(dev.as_str()),
                                        dev,
                                    )
                                    .clicked()
                                {
                                    ui_state.audio_draft.input_device = Some(dev.clone());
                                }
                            }
                        });
                    ui.end_row();

                    ui.label(theme::text_regular("Output Device:", 12.0, theme::TEXT_SECONDARY));
                    let out_label = ui_state
                        .audio_draft
                        .output_device
                        .clone()
                        .unwrap_or_else(|| audio.output_device.clone());
                    egui::ComboBox::from_id_salt("audio_out_dev_cb")
                        .width(290.0)
                        .selected_text(if out_label.is_empty() { "Default" } else { &out_label })
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_label(ui_state.audio_draft.output_device.is_none(), "Default")
                                .clicked()
                            {
                                ui_state.audio_draft.output_device = None;
                            }
                            for dev in &audio.output_devices {
                                if ui
                                    .selectable_label(
                                        ui_state.audio_draft.output_device.as_deref() == Some(dev.as_str()),
                                        dev,
                                    )
                                    .clicked()
                                {
                                    ui_state.audio_draft.output_device = Some(dev.clone());
                                }
                            }
                        });
                    ui.end_row();

                    ui.label(theme::text_regular("Sample Rate:", 12.0, theme::TEXT_SECONDARY));
                    egui::ComboBox::from_id_salt("audio_sr_cb")
                        .width(140.0)
                        .selected_text(format!("{} Hz", ui_state.audio_draft.sample_rate))
                        .show_ui(ui, |ui| {
                            let rates = if audio.available_sample_rates.is_empty() {
                                vec![44100, 48000, 96000]
                            } else {
                                audio.available_sample_rates.clone()
                            };
                            for sr in rates {
                                if ui
                                    .selectable_label(ui_state.audio_draft.sample_rate == sr, format!("{sr} Hz"))
                                    .clicked()
                                {
                                    ui_state.audio_draft.sample_rate = sr;
                                }
                            }
                        });
                    ui.end_row();

                    ui.label(theme::text_regular("Buffer Size:", 12.0, theme::TEXT_SECONDARY));
                    egui::ComboBox::from_id_salt("audio_buf_cb")
                        .width(140.0)
                        .selected_text(format!("{} samples", ui_state.audio_draft.buffer_size))
                        .show_ui(ui, |ui| {
                            for b in [64u32, 128, 256, 512, 1024, 2048] {
                                if ui
                                    .selectable_label(
                                        ui_state.audio_draft.buffer_size == b,
                                        format!("{b} samples"),
                                    )
                                    .clicked()
                                {
                                    ui_state.audio_draft.buffer_size = b;
                                }
                            }
                        });
                    ui.end_row();

                    ui.label(theme::text_regular("Playback Safety Buffer:", 12.0, theme::TEXT_SECONDARY));
                    let pb_label = |periods: u32| -> &'static str {
                        match periods {
                            0 => "Auto (Driver Default)",
                            1 => "1 Period (Tightest)",
                            2 => "2 Periods (Balanced)",
                            3 => "3 Periods (Safe)",
                            4 => "4 Periods (Max Stability)",
                            _ => "Custom",
                        }
                    };
                    egui::ComboBox::from_id_salt("audio_pb_periods_cb")
                        .width(175.0)
                        .selected_text(pb_label(ui_state.audio_draft.playback_buffer_periods))
                        .show_ui(ui, |ui| {
                            for p in [0u32, 1, 2, 3, 4] {
                                if ui
                                    .selectable_label(
                                        ui_state.audio_draft.playback_buffer_periods == p,
                                        pb_label(p),
                                    )
                                    .clicked()
                                {
                                    ui_state.audio_draft.playback_buffer_periods = p;
                                }
                            }
                        });
                    ui.end_row();

                    ui.label(theme::text_regular("MIDI Input:", 12.0, theme::TEXT_SECONDARY));
                    let midi_lbl = audio
                        .midi_selected
                        .and_then(|i| audio.midi_inputs.get(i))
                        .map(|s| s.as_str())
                        .unwrap_or("Not connected");
                    egui::ComboBox::from_id_salt("midi_in_cb")
                        .width(290.0)
                        .selected_text(midi_lbl)
                        .show_ui(ui, |ui| {
                            if ui.selectable_label(audio.midi_selected.is_none(), "Disconnect MIDI").clicked() {
                                actions.push(UiAction::ConnectMidi { index: None });
                            }
                            for (i, name) in audio.midi_inputs.iter().enumerate() {
                                if ui.selectable_label(audio.midi_selected == Some(i), name).clicked() {
                                    actions.push(UiAction::ConnectMidi { index: Some(i) });
                                }
                            }
                        });
                    ui.end_row();
                });

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.checkbox(&mut ui_state.audio_draft.low_latency, "Low-Latency Mode");
                ui.checkbox(&mut ui_state.audio_draft.raw_input, "Raw Input");
                let mut auto_ll = audio.auto_low_latency_recording;
                if ui.checkbox(&mut auto_ll, "Auto Low-Latency Record").changed() {
                    actions.push(UiAction::SetAutoLowLatencyRecording(auto_ll));
                }
            });

            // Input processing + recording offset
            let mut proc = audio.input_processing;
            let mut proc_changed = false;
            ui.horizontal(|ui| {
                ui.label(theme::text_regular("Input Processing:", 11.5, theme::TEXT_SECONDARY));
                for (mode, lbl) in [
                    (InputMode::Raw, "Raw"),
                    (InputMode::NoiseIsolated, "Noise Isolated"),
                ] {
                    if theme::active_pill_button(ui, lbl, proc.mode == mode, 24.0).clicked() {
                        proc.mode = mode;
                        proc_changed = true;
                    }
                }
                for (ch, lbl) in [
                    (InputChannel::Stereo, "Stereo"),
                    (InputChannel::Mono1, "In 1"),
                    (InputChannel::Mono2, "In 2"),
                ] {
                    if theme::active_pill_button(ui, lbl, proc.channel == ch, 24.0).clicked() {
                        proc.channel = ch;
                        proc_changed = true;
                    }
                }
            });
            if proc_changed {
                actions.push(UiAction::SetInputProcessing(proc));
            }

            let mut offset = audio.recording_offset_ms;
            let max_off = crate::recording_timing::MAX_OFFSET_MS;
            ui.horizontal(|ui| {
                ui.label(theme::text_regular("Record Compensation Offset (ms):", 11.5, theme::TEXT_SECONDARY));
                ui.add_enabled_ui(!audio.recording, |ui| {
                    if ui
                        .add(egui::DragValue::new(&mut offset).speed(0.5).range(-max_off..=max_off))
                        .changed()
                    {
                        actions.push(UiAction::SetRecordingOffset(offset));
                    }
                    if theme::outline_button(ui, "Reset", 22.0).clicked() {
                        actions.push(UiAction::SetRecordingOffset(0.0));
                    }
                });
                if audio.recording {
                    ui.label(theme::text_regular("(Locked while recording)", 10.5, ACCENT_AMBER));
                }
                ui.label(theme::text_mono(
                    format!(
                        "Monitor: {:.1} ms • Underrun: {}",
                        audio.estimated_monitor_latency_ms, audio.underruns
                    ),
                    11.0,
                    theme::TEXT_MUTED,
                ));
            });

            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(theme::text_regular(
                    "Loopback Calibration:",
                    11.5,
                    theme::TEXT_SECONDARY,
                ));
                if audio.loopback_running {
                    ui.add(egui::Spinner::new().size(14.0));
                    ui.label(theme::text_regular(
                        "Measuring round-trip latency...",
                        11.5,
                        theme::ACCENT_BLUE,
                    ));
                    if theme::outline_button(ui, "Cancel Test", 22.0).clicked() {
                        actions.push(UiAction::CancelLoopbackTest);
                    }
                } else {
                    let can_test =
                        !audio.recording && !audio.playing && !audio.input_device.is_empty();
                    let resp = ui
                        .add_enabled_ui(can_test, |ui| {
                            theme::outline_button(ui, "Measure Loopback", 22.0)
                        })
                        .inner;
                    let resp = if !can_test {
                        let reason = if audio.input_device.is_empty() {
                            "Select an active audio input device first."
                        } else {
                            "Stop playback and recording before running the loopback test."
                        };
                        resp.on_disabled_hover_text(reason)
                    } else {
                        resp.on_hover_text(
                            "Plays a short probe burst through output into input to measure and apply exact round-trip offset.",
                        )
                    };
                    if resp.clicked() {
                        actions.push(UiAction::RunLoopbackTest);
                    }
                    match &audio.loopback_result {
                        Some(Ok(m)) => {
                            ui.label(theme::text_mono(
                                format!(
                                    "Round-trip: {:.2} ms • Applied: {:+.2} ms ({} @ {} Hz, r={:.2}, SNR {:.1} dB)",
                                    m.total_round_trip_ms,
                                    m.recommended_offset_ms,
                                    m.channel_label,
                                    m.sample_rate,
                                    m.peak_correlation,
                                    m.snr_db,
                                ),
                                10.5,
                                theme::ACCENT_GREEN,
                            ));
                        }
                        Some(Err(err)) => {
                            ui.label(theme::text_regular(
                                format!("Loopback failed: {err}"),
                                10.5,
                                theme::PLAYHEAD_RED,
                            ));
                        }
                        None => {
                            ui.label(theme::text_regular(
                                "Connect output to input (cable or hardware loopback) to measure.",
                                10.5,
                                theme::TEXT_MUTED,
                            ));
                        }
                    }
                }
            });

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if theme::primary_button(ui, "Apply Audio Settings", 30.0).clicked() {
                    let d = &ui_state.audio_draft;
                    actions.push(UiAction::ConfigureAudio {
                        backend: d.backend,
                        raw_input: d.raw_input,
                        low_latency: d.low_latency,
                        input_pair: d.input_pair,
                        output_pair: d.output_pair,
                        input_device: d.input_device.clone(),
                        output_device: d.output_device.clone(),
                        sample_rate: d.sample_rate,
                        buffer_size: d.buffer_size,
                        playback_buffer_periods: d.playback_buffer_periods,
                    });
                }
                if let Some(err) = &audio.audio_error {
                    ui.label(theme::text_semibold(err, 11.5, theme::PLAYHEAD_RED));
                }
            });
        });

    ui_state.audio_settings_open = open;
}

fn show_tempo_fit_modal(
    ui_state: &mut DawUi,
    ctx: &egui::Context,
    audio: &AudioView,
    actions: &mut Vec<UiAction>,
    mut draft: crate::ui::TempoFitDialog,
) {
    let mut open = true;
    let clip = ui_state.project.find_clip(draft.clip);
    let pending = ui_state.tempo_fit_pending;
    let snapping = draft.snap_request.is_some();
    egui::Window::new("Fit Audio to Tempo")
        .open(&mut open)
        .resizable(false)
        .default_width(454.0)
        .frame(theme::main_card_frame().inner_margin(Margin::same(16)))
        .show(ctx, |ui| {
            let Some(clip) = clip else {
                ui.label("Select a clip in the arrangement.");
                return;
            };
            ui.label(format!("{} · {:.2} beats", clip.name, clip.length_beats));
            ui.add_enabled_ui(!pending && !snapping, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Target length");
                    let old_target = draft.target_beats;
                    ui.add(egui::DragValue::new(&mut draft.target_beats)
                        .range(0.01..=10_000.0).speed(0.1).max_decimals(4).suffix(" beats"));
                    if let Some([start, end]) = ui_state.project.loop_region
                        && ui.button("Use loop length").clicked()
                    {
                        draft.target_beats = end - start;
                    }
                    if old_target != draft.target_beats {
                        for marker in &mut draft.markers { marker.target_beats *= draft.target_beats / old_target; }
                    }
                });
                ui.separator();
                ui.label(format!("Source audio · {:.3} s", draft.source_seconds));
                let mut remove = None;
                egui::ScrollArea::vertical().max_height(226.0).show(ui, |ui| {
                    for (index, marker) in draft.markers.iter_mut().enumerate() {
                        ui.push_id(index, |ui| ui.horizontal(|ui| {
                            ui.add(egui::DragValue::new(&mut marker.source_seconds).range(0.0..=draft.source_seconds)
                                .speed(0.002).fixed_decimals(3).suffix(" s"));
                            ui.label("→");
                            ui.add(egui::DragValue::new(&mut marker.target_beats).range(0.0..=draft.target_beats)
                                .speed(0.02).fixed_decimals(3).suffix(" beats"));
                            if ui.button("Snap to Transient").clicked() {
                                actions.push(UiAction::SnapWarpMarker { clip: draft.clip, marker: index });
                            }
                            if ui.button("Remove").clicked() { remove = Some(index); }
                        }));
                    }
                });
                if let Some(index) = remove { draft.markers.remove(index); }
                if ui.add_enabled(draft.markers.len() < crate::audio_warp::MAX_WARP_MARKERS,
                    egui::Button::new("Add Warp Marker")).clicked()
                {
                    let mut left = (0.0, 0.0);
                    let mut widest = (0.0, 0, (0.0, 0.0));
                    for (index, (right, beat)) in draft.markers.iter().map(|m| (m.source_seconds, m.target_beats))
                        .chain([(draft.source_seconds, draft.target_beats)]).enumerate()
                    {
                        if right - left.0 > widest.0 {
                            widest = (right - left.0, index, ((left.0 + right) * 0.5, (left.1 + beat) * 0.5));
                        }
                        left = (right, beat);
                    }
                    draft.markers.insert(widest.1, crate::audio_warp::WarpMarker {
                        source_seconds: widest.2.0, target_beats: widest.2.1,
                    });
                }
            });
            let error = crate::audio_warp::WarpRequest::with_markers(&ui_state.project, draft.clip, draft.target_beats, draft.markers.clone()).err();
            if pending {
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(14.0));
                    ui.label("Fitting audio…");
                    if ui.button("Cancel").clicked() {
                        actions.push(UiAction::CancelAudioTempoFit);
                    }
                });
            } else if snapping {
                ui.label("Finding the nearby transient…");
            } else {
                if let Some(error) = &error {
                    ui.label(error);
                }
                if ui.add_enabled(
                    error.is_none() && !audio.recording
                        && (!draft.markers.is_empty() || clip.warp_source.is_some() || (draft.target_beats - clip.length_beats).abs() > 1e-6),
                    egui::Button::new("Fit and keep pitch"),
                ).clicked() {
                    actions.push(UiAction::FitAudioTempo { clip: draft.clip, target_beats: draft.target_beats, markers: draft.markers.clone() });
                }
            }
            if !ui_state.tempo_fit_message.is_empty() {
                ui.label(&ui_state.tempo_fit_message);
            }
        });
    ui_state.tempo_fit_dialog = open.then_some(draft);
    if !open && pending {
        actions.push(UiAction::CancelAudioTempoFit);
    }
}

fn show_tuner_modal(
    ui_state: &mut DawUi,
    ctx: &egui::Context,
    audio: &AudioView,
    actions: &mut Vec<UiAction>,
) {
    let mut open = ui_state.tuner_open;
    let mut settings = audio.tuner_settings;
    let mut changed = false;

    egui::Window::new(format!("{} Guitar & Bass Tuner", phosphor::regular::GUITAR))
        .open(&mut open)
        .default_width(340.0)
        .resizable(false)
        .frame(theme::main_card_frame().inner_margin(Margin::same(16)))
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                changed |= ui.checkbox(&mut settings.enabled, "Enable Tuner").changed();
            });
            ui.horizontal(|ui| {
                ui.label(theme::text_regular("Source:", 11.5, theme::TEXT_SECONDARY));
                for (src, lbl) in [(TunerSource::Input1, "Input 1"), (TunerSource::Input2, "Input 2")] {
                    if theme::active_pill_button(ui, lbl, settings.source == src, 24.0).clicked() {
                        settings.source = src;
                        changed = true;
                    }
                }
                ui.label(theme::text_regular("A4:", 11.5, theme::TEXT_SECONDARY));
                changed |= ui
                    .add(egui::DragValue::new(&mut settings.reference_hz).speed(0.5).range(400.0..=480.0).suffix(" Hz"))
                    .changed();
            });

            ui.add_space(10.0);
            let previous = settings.preset;
            egui::ComboBox::from_id_salt("tuner_tuning_preset")
                .width(ui.available_width())
                .height(280.0)
                .selected_text(settings.preset.label())
                .show_ui(ui, |ui| {
                    for &preset in TunerPreset::ALL {
                        ui.selectable_value(&mut settings.preset, preset, preset.label());
                    }
                });
            if changed || settings.preset != previous {
                actions.push(UiAction::SetTunerSettings(settings));
            }

            let key = ui.make_persistent_id(("tuner_string_target", settings.preset));
            let mut locked: Option<usize> = ui.data(|data| data.get_temp(key).flatten());
            let reading = audio.tuner_reading.filter(|r| settings.enabled && r.state == TunerState::Tracking);
            let midi_notes = settings.preset.notes();
            let detected = reading.and_then(|r| settings.preset.target(r.frequency_hz, settings.reference_hz, None));
            if !midi_notes.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    if theme::active_pill_button(ui, "Auto", locked.is_none(), 24.0).clicked() {
                        locked = None;
                    }
                    for (i, &note) in midi_notes.iter().enumerate() {
                        let text = format!("{} {}", midi_notes.len() - i, tuner::note_name(note));
                        let active = locked.or(detected.as_ref().and_then(|t| t.string)) == Some(i);
                        if theme::active_pill_button(ui, &text, active, 24.0).clicked() {
                            locked = Some(i);
                        }
                    }
                });
                ui.data_mut(|data| data.insert_temp(key, locked));
            }
            let target = reading.and_then(|r| settings.preset.target(r.frequency_hz, settings.reference_hz, locked));
            let note_lbl = target
                .as_ref()
                .map(|target| target.midi_note)
                .or_else(|| locked.and_then(|i| midi_notes.get(i).copied()))
                .map_or_else(|| "—".into(), tuner::note_name);
            let freq_lbl = match (reading, target.as_ref()) {
                (Some(reading), Some(target)) => format!(
                    "{} · {:.2} Hz · {:+.1} cents",
                    tuner::note_name(reading.midi_note),
                    reading.frequency_hz,
                    target.cents,
                ),
                _ if !settings.enabled => "Tuner off".into(),
                _ if audio.tuner_reading.is_some_and(|r| r.state == TunerState::NoInput) => {
                    "Selected input unavailable".into()
                }
                _ => "Pluck one open string".into(),
            };
            let in_tune = target.as_ref().is_some_and(|t| t.cents.abs() < 5.0);

            ui.vertical_centered(|ui| {
                ui.label(theme::text_bold(
                    note_lbl,
                    36.0,
                    if in_tune { ACCENT_GREEN } else { theme::TEXT_PRIMARY },
                ));
                ui.label(theme::text_mono(freq_lbl, 12.0, theme::TEXT_MUTED));
            });

            // Cents meter bar
            let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::hover());
            let p = ui.painter();
            p.rect_filled(rect, 6.0, theme::SURFACE_MUTED);
            p.line_segment(
                [Pos2::new(rect.center().x, rect.top()), Pos2::new(rect.center().x, rect.bottom())],
                Stroke::new(2.0_f32, ACCENT_GREEN),
            );
            if let Some(target) = target {
                let norm = (target.cents as f32 / 50.0).clamp(-1.0, 1.0);
                let x = rect.center().x + norm * (rect.width() * 0.45);
                let col = if in_tune { ACCENT_GREEN } else { ACCENT_AMBER };
                p.circle_filled(Pos2::new(x, rect.center().y), 6.0, col);
            }
        });

    ui_state.tuner_open = open;
}

fn show_chord_map_modal(
    ui_state: &mut DawUi,
    ctx: &egui::Context,
    audio: &AudioView,
    actions: &mut Vec<UiAction>,
) {
    let mut open = ui_state.chord_map.open;

    egui::Window::new(format!("{} Interactive Chord Map", phosphor::regular::MUSIC_NOTES))
        .open(&mut open)
        .default_width(680.0)
        .default_height(460.0)
        .frame(theme::main_card_frame().inner_margin(Margin::same(16)))
        .show(ctx, |ui| {
            // Controls row
            ui.horizontal_wrapped(|ui| {
                ui.label(theme::text_semibold("Root Note:", 11.5, theme::TEXT_PRIMARY));
                egui::ComboBox::from_id_salt("cmap_root_cb")
                    .width(64.0)
                    .selected_text(pitch_class_name(ui_state.chord_map.root_pc))
                    .show_ui(ui, |ui| {
                        for pc in 0..12u8 {
                            if ui
                                .selectable_label(ui_state.chord_map.root_pc == pc, pitch_class_name(pc))
                                .clicked()
                            {
                                ui_state.chord_map.root_pc = pc;
                            }
                        }
                    });
                ui.checkbox(&mut ui_state.chord_map.key_minor, "Minor");
                ui.checkbox(&mut ui_state.chord_map.include_seventh, "7th");
                ui.checkbox(&mut ui_state.chord_map.include_borrowed, "Borrowed");

                egui::ComboBox::from_id_salt("cmap_style_cb")
                    .width(155.0)
                    .selected_text(ui_state.chord_map.style.name())
                    .show_ui(ui, |ui| {
                        for &st in MapStyle::ALL {
                            if ui
                                .selectable_label(ui_state.chord_map.style == st, st.name())
                                .clicked()
                            {
                                ui_state.chord_map.style = st;
                            }
                        }
                    });
            });

            let options = GraphOptions {
                key_root: ui_state.chord_map.root_pc,
                mode: if ui_state.chord_map.key_minor {
                    TonalMode::Minor
                } else {
                    TonalMode::Major
                },
                sevenths: ui_state.chord_map.include_seventh,
                borrowed: ui_state.chord_map.include_borrowed,
                secondary_dominants: ui_state.chord_map.options.secondary_dominants,
                selected: ui_state.chord_map.selected_node,
                chromatic: ui_state.chord_map.options.chromatic,
                style: ui_state.chord_map.style,
            };
            let graph = build_graph(options);

            ui.add_space(6.0);
            ui.label(theme::text_semibold(
                "Click chords to add to progression:",
                11.5,
                theme::TEXT_MUTED,
            ));
            ui.add_space(4.0);

            egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for node in &graph.nodes {
                        let sel = ui_state.chord_map.selected_node == Some(node.id);
                        let lbl = format!("{} ({})", node.label, node.roman);
                        if theme::active_pill_button(ui, &lbl, sel, 28.0).clicked() {
                            ui_state.chord_map.selected_node = Some(node.id);
                            ui_state.chord_map.progression.push(node.id);
                            let notes = voice_chord_for_style(
                                node.id,
                                &[],
                                ui_state.chord_map.style,
                            );
                            actions.push(UiAction::PreviewChordMap { chords: vec![notes] });
                        }
                    }
                });
            });

            ui.add_space(8.0);
            ui.separator();
            ui.add_space(6.0);

            // Progression strip
            let prog_labels: Vec<String> = ui_state
                .chord_map
                .progression
                .iter()
                .filter_map(|id| graph.node(*id).map(|n| n.label.clone()))
                .collect();
            ui.label(theme::text_bold(
                format!(
                    "Progression ({} chords): {}",
                    ui_state.chord_map.progression.len(),
                    if prog_labels.is_empty() {
                        "— click chords above —".into()
                    } else {
                        prog_labels.join("  →  ")
                    }
                ),
                12.0,
                ACCENT_BLUE,
            ));

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if audio.chord_map_preview_index.is_some() {
                    if theme::active_pill_button(ui, "Stop Preview", true, 28.0).clicked() {
                        actions.push(UiAction::StopChordMap);
                    }
                } else if theme::outline_button(ui, "Preview Progression", 28.0).clicked() {
                    let mut prev = Vec::new();
                    let mut chords = Vec::new();
                    for &cid in &ui_state.chord_map.progression {
                        let v = voice_chord_for_style(cid, &prev, ui_state.chord_map.style);
                        prev = v.clone();
                        chords.push(v);
                    }
                    if !chords.is_empty() {
                        actions.push(UiAction::PreviewChordMap { chords });
                    }
                }

                if theme::outline_button(ui, "Clear", 28.0).clicked() {
                    ui_state.chord_map.progression.clear();
                }

                if theme::primary_button(ui, "Insert into Harmony Lane", 28.0).clicked()
                    && !ui_state.chord_map.progression.is_empty()
                {
                    ui_state.checkpoint();
                    let start = ui_state
                        .project
                        .harmony
                        .iter()
                        .map(|h| h.start_beat + h.length_beats)
                        .fold(0.0, f64::max);
                    let beats_each = ui_state.chord_map.insert_bars * ui_state.project.beats_per_bar().max(0.25);
                    let mut cursor = start;
                    let mut prev = Vec::new();
                    for &cid in &ui_state.chord_map.progression {
                        let node_opt = graph.node(cid);
                        let symbol = node_opt
                            .map(|n| n.label.clone())
                            .unwrap_or_else(|| "C".into());
                        let roman = node_opt.map(|n| n.roman.clone()).unwrap_or_default();
                        let explanation = node_opt.map(|n| n.explanation.clone()).unwrap_or_default();
                        let notes = voice_chord_for_style(cid, &prev, ui_state.chord_map.style);
                        prev = notes.clone();
                        ui_state.project.harmony.push(HarmonyEvent {
                            id: Uuid::new_v4(),
                            name: symbol,
                            start_beat: cursor,
                            length_beats: beats_each,
                            locked: false,
                            chord: Some(ChordData {
                                root: cid.root,
                                quality: cid.quality,
                                notes,
                                roman,
                                explanation,
                                seed: 0,
                            }),
                        });
                        cursor += beats_each;
                    }
                    ui_state.project_changed();
                    actions.push(UiAction::ProjectChanged);
                }

                if theme::outline_button(ui, "Insert into MIDI Track", 28.0).clicked()
                    && !ui_state.chord_map.progression.is_empty()
                    && let Some(tid) = ui_state.selected_track
                        && ui_state
                            .project
                            .find_track(tid)
                            .is_some_and(|t| t.kind == TrackKind::Midi)
                        {
                            ui_state.checkpoint();
                            let insert_bars = ui_state.chord_map.insert_bars;
                            let progression = ui_state.chord_map.progression.clone();
                            let map_style = ui_state.chord_map.style;
                            let bpb = ui_state.project.beats_per_bar().max(0.25);
                            if let Some(track) = ui_state.project.find_track_mut(tid) {
                                let beats_each = insert_bars * bpb;
                                let start = track
                                    .clips
                                    .iter()
                                    .map(|c| c.start_beat + c.length_beats)
                                    .fold(0.0, f64::max);
                                let mut notes = Vec::new();
                                let mut prev = Vec::new();
                                for (i, cid) in progression.iter().enumerate() {
                                    let voiced = voice_chord_for_style(*cid, &prev, map_style);
                                    prev = voiced.clone();
                                    let st = i as f64 * beats_each;
                                    for p in voiced {
                                        notes.push(Note {
                                            pitch: p,
                                            start_beat: st,
                                            length_beats: (beats_each - 0.1).max(0.5),
                                            velocity: 0.8,
                                            string_position: None,
                                        });
                                    }
                                }
                                let cid_clip = Uuid::new_v4();
                                track.clips.push(Clip {
                                    id: cid_clip,
                                    name: "Chord Progression".into(),
                                    start_beat: start,
                                    length_beats: progression.len() as f64 * beats_each,
                                    source_offset_beats: 0.0,
                                    locked: false,
                                    source_clip: None,
                                    audio_edit: Default::default(),
                                    warp_source: None,
                                    midi_controls: Vec::new(),
                                    content: ClipContent::Midi { notes },
                                });
                                ui_state.selected_clip = Some(cid_clip);
                                ui_state.project_changed();
                                actions.push(UiAction::ProjectChanged);
                            }
                        }
            });
            let _ = (ChordFunction::Tonic, ChordFamily::Major);
        });

    ui_state.chord_map.open = open;
}

fn show_separation_modal(
    ui_state: &mut DawUi,
    ctx: &egui::Context,
    audio: &AudioView,
    actions: &mut Vec<UiAction>,
) {
    let mut open = ui_state.separation_dialog.open;

    egui::Window::new(format!("{} AI Stem Separation", phosphor::regular::WAVEFORM))
        .open(&mut open)
        .default_width(460.0)
        .resizable(false)
        .frame(theme::main_card_frame().inner_margin(Margin::same(16)))
        .show(ctx, |ui| {
            let busy = audio.separation.status.busy();

            ui.horizontal(|ui| {
                if theme::outline_button(ui, "Choose Audio File...", 28.0).clicked() && !busy {
                    actions.push(UiAction::ChooseSeparationAudio);
                }
                if theme::outline_button(ui, "Import Existing Results...", 28.0).clicked() && !busy {
                    actions.push(UiAction::ImportSeparationResults);
                }
                if let Some(name) = &audio.separation.chosen_file_name {
                    ui.label(theme::text_semibold(name, 12.0, ACCENT_BLUE));
                } else if let Some(cid) = ui_state.separation_dialog.source_clip {
                    let cname = ui_state
                        .project
                        .tracks
                        .iter()
                        .flat_map(|t| t.clips.iter())
                        .find(|c| c.id == cid)
                        .map(|c| c.name.as_str())
                        .unwrap_or("Selected Clip");
                    ui.label(theme::text_semibold(cname, 12.0, ACCENT_BLUE));
                }
            });

            ui.add_space(8.0);
            ui.label(theme::text_semibold("Extracted stems:", 11.5, theme::TEXT_PRIMARY));
            ui.horizontal_wrapped(|ui| {
                for (name, checked) in &mut ui_state.separation_dialog.stems {
                    ui.checkbox(checked, name.as_str());
                }
            });

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.checkbox(&mut ui_state.separation_dialog.stereo_positions, "Preserve stereo positions");
                ui.checkbox(&mut ui_state.separation_dialog.mute_source, "Mute source clip when finished");
            });

            ui.add_space(8.0);
            if busy {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(theme::text_regular(&audio.separation.phase, 12.0, theme::TEXT_PRIMARY));
                });
                if let Some(p) = audio.separation.progress {
                    ui.add(egui::ProgressBar::new(p).show_percentage());
                }
            } else if !audio.separation.message.is_empty() {
                ui.label(theme::text_regular(&audio.separation.message, 12.0, theme::TEXT_SECONDARY));
            }

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if busy {
                    if theme::outline_button(ui, "Cancel", 28.0).clicked() {
                        actions.push(UiAction::CancelSeparation);
                    }
                } else {
                    if theme::primary_button(ui, "Start Stem Separation", 28.0).clicked() {
                        let labels: Vec<String> = ui_state
                            .separation_dialog
                            .stems
                            .iter()
                            .filter_map(|(k, &v)| v.then_some(k.clone()))
                            .collect();
                        actions.push(UiAction::StartSeparation {
                            source_clip: ui_state.separation_dialog.source_clip,
                            labels,
                            stereo_positions: ui_state.separation_dialog.stereo_positions,
                        });
                    }
                    if audio.separation.can_resume && theme::outline_button(ui, "Resume", 28.0).clicked() {
                        actions.push(UiAction::ResumeSeparation);
                    }
                    if audio.separation.status == UiSeparationStatus::Completed
                        && theme::primary_button(ui, "Apply to Timeline", 28.0).clicked() {
                            actions.push(UiAction::ApplySeparationResults {
                                mute_source: ui_state.separation_dialog.mute_source,
                            });
                        }
                }
            });
        });

    ui_state.separation_dialog.open = open;
}

fn show_transcription_modal(
    ui_state: &mut DawUi,
    ctx: &egui::Context,
    audio: &AudioView,
    actions: &mut Vec<UiAction>,
) {
    let mut open = ui_state.transcription_dialog.open;

    egui::Window::new(format!("{} Audio → MIDI Transcription", phosphor::regular::PIANO_KEYS))
        .open(&mut open)
        .default_width(450.0)
        .resizable(false)
        .frame(theme::main_card_frame().inner_margin(Margin::same(16)))
        .show(ctx, |ui| {
            let busy = audio.transcription.status.busy();

            ui.horizontal(|ui| {
                if theme::outline_button(ui, "Choose Audio File...", 28.0).clicked() && !busy {
                    actions.push(UiAction::ChooseTranscriptionAudio);
                }
                if let Some(name) = &audio.transcription.chosen_file_name {
                    ui.label(theme::text_semibold(name, 12.0, ACCENT_BLUE));
                }
            });

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(theme::text_regular("Instrument Model:", 12.0, theme::TEXT_SECONDARY));
                for role in crate::transcription::ROLES {
                    if theme::active_pill_button(
                        ui,
                        role,
                        ui_state.transcription_dialog.role == role,
                        24.0,
                    )
                    .clicked()
                    {
                        ui_state.transcription_dialog.role = role.to_string();
                    }
                }
            });

            ui.add_space(8.0);
            if busy {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(theme::text_regular(&audio.transcription.phase, 12.0, theme::TEXT_PRIMARY));
                });
                if let Some(p) = audio.transcription.progress {
                    ui.add(egui::ProgressBar::new(p).show_percentage());
                }
            } else if !audio.transcription.message.is_empty() {
                ui.label(theme::text_regular(&audio.transcription.message, 12.0, theme::TEXT_SECONDARY));
            }
            if audio.transcription.note_count > 0 {
                ui.label(theme::text_semibold(
                    format!("Detected {} MIDI notes", audio.transcription.note_count),
                    12.0,
                    ACCENT_GREEN,
                ));
            }

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if busy {
                    if theme::outline_button(ui, "Cancel", 28.0).clicked() {
                        actions.push(UiAction::CancelTranscription);
                    }
                } else {
                    if theme::primary_button(ui, "Convert to MIDI", 28.0).clicked() {
                        actions.push(UiAction::StartTranscription {
                            source_clip: ui_state.transcription_dialog.source_clip,
                            role: ui_state.transcription_dialog.role.clone(),
                        });
                    }
                    if audio.transcription.can_resume && theme::outline_button(ui, "Resume", 28.0).clicked() {
                        actions.push(UiAction::ResumeTranscription);
                    }
                    if audio.transcription.status == UiTranscriptionStatus::Completed
                        && theme::primary_button(ui, "Apply MIDI Track", 28.0).clicked() {
                            actions.push(UiAction::ApplyTranscription);
                        }
                }
            });
        });

    ui_state.transcription_dialog.open = open;
}

fn show_cache_modal(
    ui_state: &mut DawUi,
    ctx: &egui::Context,
    audio: &AudioView,
    actions: &mut Vec<UiAction>,
) {
    let mut open = ui_state.cache_open;
    egui::Window::new(format!("{} Cache Manager", phosphor::regular::HARD_DRIVES))
        .open(&mut open)
        .default_width(420.0)
        .resizable(false)
        .frame(theme::main_card_frame().inner_margin(Margin::same(16)))
        .show(ctx, |ui| {
            let mb = audio.cache_status.used_bytes as f64 / (1024.0 * 1024.0);
            ui.label(theme::text_bold(
                format!(
                    "{} files • {:.1} MB used",
                    audio.cache_status.file_count, mb
                ),
                12.5,
                theme::TEXT_PRIMARY,
            ));
            if !audio.cache_status.status.is_empty() {
                ui.label(theme::text_regular(&audio.cache_status.status, 11.5, theme::TEXT_MUTED));
            }
            ui.add_space(6.0);
            let mut cs = ui_state.project.cache_settings.clone();
            let mut changed = false;
            changed |= ui.checkbox(&mut cs.enabled, "Auto-Freeze Heavy VST Tracks on Idle").changed();
            ui.horizontal(|ui| {
                ui.label(theme::text_regular("Mode:", 11.5, theme::TEXT_SECONDARY));
                for st in CacheStorage::ALL {
                    if theme::active_pill_button(ui, st.name(), cs.storage == st, 24.0).clicked() {
                        cs.storage = st;
                        changed = true;
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label(theme::text_regular(
                    "Granularity:",
                    11.5,
                    theme::TEXT_SECONDARY,
                ));
                for gr in CacheGranularity::ALL {
                    if theme::active_pill_button(ui, gr.name(), cs.granularity == gr, 24.0)
                        .clicked()
                    {
                        cs.granularity = gr;
                        changed = true;
                    }
                }
            });
            if changed {
                ui_state.project.cache_settings = cs;
                ui_state.project_changed();
                actions.push(UiAction::ProjectChanged);
            }

            ui.add_space(8.0);
            for (tid, st) in &audio.cache_status.states {
                let name = ui_state
                    .project
                    .find_track(*tid)
                    .map(|t| t.name.as_str())
                    .unwrap_or("Track");
                let summary = audio
                    .cache_status
                    .region_summaries
                    .get(tid)
                    .map(|s| format!(" ({s})"))
                    .unwrap_or_default();
                ui.horizontal(|ui| {
                    ui.label(theme::text_regular(
                        format!("{name}: {st}{summary}"),
                        11.5,
                        theme::TEXT_PRIMARY,
                    ));
                    if theme::outline_button(ui, "Re-freeze", 22.0).clicked() {
                        actions.push(UiAction::RetryAutoFreeze { track: *tid });
                    }
                });
            }

            ui.add_space(8.0);
            if theme::outline_button(ui, "Clean Unused Cache", 28.0).clicked() {
                actions.push(UiAction::CleanCache);
            }
        });
    ui_state.cache_open = open;
}

fn show_help_modal(ui_state: &mut DawUi, ctx: &egui::Context) {
    let mut open = ui_state.help_open;
    egui::Window::new(format!("{} Keyboard Shortcuts & Help", phosphor::regular::QUESTION))
        .open(&mut open)
        .default_width(400.0)
        .resizable(false)
        .frame(theme::main_card_frame().inner_margin(Margin::same(16)))
        .show(ctx, |ui| {
            let shortcuts = [
                ("Space", "Play / Stop Playback"),
                ("R", "Start / Stop Recording"),
                ("Home", "Rewind Playhead & Start to Bar 1"),
                ("Esc", "Close Modals & All Notes Off (Panic)"),
                ("Ctrl + N / O", "New Project / Open Project"),
                ("Ctrl + S / Ctrl + Shift + S", "Save / Save Project As"),
                ("Ctrl + Z / Ctrl + Y", "Undo / Redo Changes"),
                ("Ctrl + C / Ctrl + X / Ctrl + V", "Copy / Cut / Paste Clip or Notes"),
                ("Ctrl + D / Ctrl + E", "Duplicate / Split Clip at Playhead"),
                ("Ctrl + A", "Select All Notes in Active MIDI Clip"),
                ("Delete / Backspace", "Delete Selected Clip / Notes"),
                ("Ctrl + Mouse Scroll", "Zoom Timeline & Piano Roll Horizontally"),
                ("Double-click Timeline", "Create New Empty MIDI Clip"),
                ("A..K / W, E, T, Y, U", "Play Piano Notes (QWERTY)"),
                ("- / +", "Lower / Raise Keyboard Octave"),
            ];
            egui::Grid::new("help_shortcuts_grid")
                .num_columns(2)
                .spacing([16.0, 6.0])
                .show(ui, |ui| {
                    for (k, desc) in shortcuts {
                        ui.label(theme::text_mono(k, 11.5, ACCENT_BLUE));
                        ui.label(theme::text_regular(desc, 12.0, theme::TEXT_PRIMARY));
                        ui.end_row();
                    }
                });
        });
    ui_state.help_open = open;
    let _ = (Color32::WHITE, CornerRadius::ZERO, Pos2::ZERO, Rect::NOTHING, Stroke::NONE, StrokeKind::Inside, Align2::CENTER_CENTER);
}
