use crate::audio::{AudioBackend, InputChannel, InputMode};
use crate::auto_mix::AutoMixStyle;
use crate::cache::{CacheGranularity, CacheStorage};
use crate::chord_map::{
    ChordFamily, ChordFunction, GraphOptions, MapStyle, build_graph, voice_chord_for_style,
};
use crate::harmony::{ChordData, TonalMode, pitch_class_name};
use crate::master_assistant::{MasterTarget, SAMPLE_RATE as MASTER_SAMPLE_RATE};
use crate::mix_assistant::{BAND_LABELS, MAX_ANALYSIS_SECONDS, MixMetrics};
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
        show_assistant_modal(ui_state, ctx, audio, actions);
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

fn show_assistant_modal(
    ui_state: &mut DawUi,
    ctx: &egui::Context,
    _audio: &AudioView,
    actions: &mut Vec<UiAction>,
) {
    let mut open = ui_state.assistant_modal != AssistantModal::None;
    egui::Window::new(format!("{} Mix & Master Assistant", phosphor::regular::SPARKLE))
        .open(&mut open)
        .default_width(660.0)
        .default_height(560.0)
        .frame(theme::main_card_frame().inner_margin(Margin::same(16)))
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                for (m, lbl) in [
                    (AssistantModal::Mix, "Mix Assistant"),
                    (AssistantModal::AutoMix, "Auto-Mix"),
                    (AssistantModal::Master, "Master Assistant"),
                ] {
                    if theme::active_pill_button(ui, lbl, ui_state.assistant_modal == m, 28.0)
                        .clicked()
                    {
                        ui_state.assistant_modal = m;
                    }
                }
            });
            ui.add_space(8.0);
            ui.separator();
            ui.add_space(8.0);

            match ui_state.assistant_modal {
                AssistantModal::Mix => show_mix_assistant_tab(ui, ui_state, actions),
                AssistantModal::AutoMix => show_auto_mix_tab(ui, ui_state, actions),
                AssistantModal::Master => show_master_assistant_tab(ui, ui_state, actions),
                AssistantModal::None => {}
            }
        });

    if !open {
        ui_state.assistant_modal = AssistantModal::None;
    }
}

fn assistant_time_window(
    project: &crate::model::Project,
    start_beat: f64,
    length_beats: f64,
) -> (f64, bool, Option<&'static str>) {
    let end_beat = start_beat + length_beats;
    let seconds = project.seconds_between(start_beat, end_beat);
    let end_seconds = project.seconds_at_beat(end_beat);
    if !start_beat.is_finite()
        || start_beat < 0.0
        || !length_beats.is_finite()
        || length_beats <= 0.0
    {
        return (seconds, false, Some("Analysis range must be finite and positive."));
    }
    if seconds <= 0.0 || seconds > MAX_ANALYSIS_SECONDS {
        return (
            seconds,
            false,
            Some("Analysis range must be under 120 seconds."),
        );
    }
    if end_seconds > 1200.0 {
        return (
            seconds,
            false,
            Some("Analysis end position exceeds the 20-minute limit."),
        );
    }
    (seconds, true, None)
}

fn assistant_bar_range_row(
    ui: &mut egui::Ui,
    project: &crate::model::Project,
    start_beat: &mut f64,
    length_beats: &mut f64,
) -> bool {
    let mut changed = false;
    let bpb = project.beats_per_bar().max(1.0);
    let mut start_bar = (*start_beat / bpb) + 1.0;
    let mut length_bars = *length_beats / bpb;
    let (seconds, valid, err) = assistant_time_window(project, *start_beat, *length_beats);

    ui.horizontal_wrapped(|ui| {
        ui.label(theme::text_regular("Start Bar:", 11.5, theme::TEXT_SECONDARY));
        if ui
            .add(
                egui::DragValue::new(&mut start_bar)
                    .range(1.0..=512.0)
                    .speed(0.1)
                    .fixed_decimals(2),
            )
            .changed()
        {
            *start_beat = ((start_bar - 1.0) * bpb).max(0.0);
            changed = true;
        }
        ui.label(theme::text_regular("Length Bars:", 11.5, theme::TEXT_SECONDARY));
        if ui
            .add(
                egui::DragValue::new(&mut length_bars)
                    .range(0.25..=128.0)
                    .speed(0.1)
                    .fixed_decimals(2),
            )
            .changed()
        {
            *length_beats = (length_bars * bpb).max(0.25);
            changed = true;
        }
        if let Some([ls, le]) = project.loop_region
            && le > ls
            && theme::outline_button(ui, "Use Loop", 24.0).clicked()
        {
            *start_beat = ls.max(0.0);
            *length_beats = (le - ls).max(0.25);
            changed = true;
        }
        let dur_color = if valid {
            theme::TEXT_MUTED
        } else {
            theme::PLAYHEAD_RED
        };
        ui.label(theme::text_mono(format!("{seconds:.1} s"), 11.0, dur_color));
    });
    if let Some(msg) = err {
        ui.label(theme::text_regular(msg, 11.0, theme::PLAYHEAD_RED));
    }
    changed
}

fn format_opt_metric(val: Option<f32>, fmt: impl FnOnce(f32) -> String) -> String {
    val.map_or_else(|| "—".to_string(), fmt)
}

fn show_mix_metrics_card(
    ui: &mut egui::Ui,
    metrics: &MixMetrics,
    true_peak_db: Option<f32>,
    sample_rate: u32,
    heading: &str,
) {
    egui::Frame::new()
        .fill(theme::SURFACE_SUBTLE)
        .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(theme::text_semibold(heading, 11.5, theme::TEXT_PRIMARY));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(theme::text_mono(
                        format!("{sample_rate} Hz"),
                        10.5,
                        theme::TEXT_MUTED,
                    ));
                });
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                let lufs = format_opt_metric(metrics.loudness_lufs, |v| format!("{v:.1} LUFS"));
                let peak = format_opt_metric(metrics.peak_db, |v| format!("{v:.1} dBFS"));
                let crest = format_opt_metric(metrics.crest_db, |v| format!("{v:.1} dB"));
                let corr = format_opt_metric(metrics.correlation, |v| format!("{v:+.2}"));
                let width = format!("{:.0}%", metrics.stereo_width * 100.0);

                ui.label(theme::text_regular("Loudness:", 11.0, theme::TEXT_MUTED));
                ui.label(theme::text_mono(lufs, 11.0, theme::TEXT_PRIMARY));
                ui.separator();
                ui.label(theme::text_regular("Peak:", 11.0, theme::TEXT_MUTED));
                ui.label(theme::text_mono(peak, 11.0, theme::TEXT_PRIMARY));
                if let Some(tp) = true_peak_db {
                    ui.separator();
                    ui.label(theme::text_regular("Est. True Peak:", 11.0, theme::TEXT_MUTED));
                    let tp_color = if tp > -0.9 {
                        ACCENT_AMBER
                    } else {
                        theme::TEXT_PRIMARY
                    };
                    ui.label(theme::text_mono(format!("{tp:.1} dBTP"), 11.0, tp_color));
                }
                ui.separator();
                ui.label(theme::text_regular("Crest:", 11.0, theme::TEXT_MUTED));
                ui.label(theme::text_mono(crest, 11.0, theme::TEXT_PRIMARY));
                ui.separator();
                ui.label(theme::text_regular("Corr:", 11.0, theme::TEXT_MUTED));
                ui.label(theme::text_mono(corr, 11.0, theme::TEXT_PRIMARY));
                ui.separator();
                ui.label(theme::text_regular("Width:", 11.0, theme::TEXT_MUTED));
                ui.label(theme::text_mono(width, 11.0, theme::TEXT_PRIMARY));
            });
        });
}

fn show_mix_locks_matrix(ui: &mut egui::Ui, ui_state: &mut DawUi, actions: &mut Vec<UiAction>) {
    ui.collapsing("Mix Locks (Protect Gain, EQ, Comp, Pan)", |ui| {
        let mut any_changed = false;
        egui::Grid::new("mix_assistant_locks_grid")
            .num_columns(5)
            .spacing([14.0, 4.0])
            .show(ui, |ui| {
                ui.label(theme::text_semibold("Channel", 11.0, theme::TEXT_SECONDARY));
                ui.label(theme::text_semibold("Gain", 11.0, theme::TEXT_SECONDARY));
                ui.label(theme::text_semibold("EQ", 11.0, theme::TEXT_SECONDARY));
                ui.label(theme::text_semibold("Comp", 11.0, theme::TEXT_SECONDARY));
                ui.label(theme::text_semibold("Pan", 11.0, theme::TEXT_SECONDARY));
                ui.end_row();

                ui.label(theme::text_semibold("Master", 11.5, theme::TEXT_PRIMARY));
                let mut m_locks = ui_state.project.master_mix_locks;
                let mut m_dirty = false;
                m_dirty |= ui.checkbox(&mut m_locks.gain, "").changed();
                m_dirty |= ui.checkbox(&mut m_locks.eq, "").changed();
                m_dirty |= ui.checkbox(&mut m_locks.compression, "").changed();
                m_dirty |= ui.checkbox(&mut m_locks.pan, "").changed();
                if m_dirty {
                    ui_state.checkpoint();
                    ui_state.project.master_mix_locks = m_locks;
                    any_changed = true;
                }
                ui.end_row();

                for idx in 0..ui_state.project.tracks.len() {
                    let name = ui_state.project.tracks[idx].name.clone();
                    let mut t_locks = ui_state.project.tracks[idx].mix_locks;
                    let mut t_dirty = false;
                    ui.label(theme::text_regular(name, 11.5, theme::TEXT_PRIMARY));
                    t_dirty |= ui.checkbox(&mut t_locks.gain, "").changed();
                    t_dirty |= ui.checkbox(&mut t_locks.eq, "").changed();
                    t_dirty |= ui.checkbox(&mut t_locks.compression, "").changed();
                    t_dirty |= ui.checkbox(&mut t_locks.pan, "").changed();
                    if t_dirty {
                        ui_state.checkpoint();
                        ui_state.project.tracks[idx].mix_locks = t_locks;
                        any_changed = true;
                    }
                    ui.end_row();
                }
            });
        if any_changed {
            ui_state.project_changed();
            actions.push(UiAction::ProjectChanged);
        }
    });
}

fn show_mix_assistant_tab(ui: &mut egui::Ui, ui_state: &mut DawUi, actions: &mut Vec<UiAction>) {
    let locked_ui = ui_state.mix_pending_flag || ui_state.mix_previewing;
    ui.add_enabled_ui(!locked_ui, |ui| {
        let mut settings = ui_state.project.mix_settings.clone();
        let mut settings_changed = assistant_bar_range_row(
            ui,
            &ui_state.project,
            &mut settings.start_beat,
            &mut settings.length_beats,
        );
        ui.horizontal_wrapped(|ui| {
            let scope_name = settings
                .selected_track
                .and_then(|id| ui_state.project.find_track(id))
                .map_or_else(|| "All Tracks".to_string(), |t| t.name.clone());
            ui.label(theme::text_regular("Scope:", 11.5, theme::TEXT_SECONDARY));
            egui::ComboBox::from_id_salt("mix_scope_combo")
                .selected_text(scope_name)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(settings.selected_track.is_none(), "All Tracks")
                        .clicked()
                    {
                        settings.selected_track = None;
                        settings_changed = true;
                    }
                    for track in &ui_state.project.tracks {
                        if ui
                            .selectable_label(settings.selected_track == Some(track.id), &track.name)
                            .clicked()
                        {
                            settings.selected_track = Some(track.id);
                            settings_changed = true;
                        }
                    }
                });

            ui.label(theme::text_regular("Target Peak:", 11.5, theme::TEXT_SECONDARY));
            if ui
                .add(
                    egui::DragValue::new(&mut settings.target_peak_db)
                        .range(-24.0..=-1.0)
                        .speed(0.1)
                        .fixed_decimals(1)
                        .suffix(" dBFS"),
                )
                .changed()
            {
                settings_changed = true;
            }
        });
        if settings_changed {
            ui_state.checkpoint();
            ui_state.project.mix_settings = settings;
            ui_state.project_changed();
            actions.push(UiAction::ProjectChanged);
        }
        show_mix_locks_matrix(ui, ui_state, actions);
    });

    ui.add_space(6.0);
    let (_, range_valid, _) = assistant_time_window(
        &ui_state.project,
        ui_state.project.mix_settings.start_beat,
        ui_state.project.mix_settings.length_beats,
    );
    ui.horizontal(|ui| {
        if ui_state.mix_pending_flag {
            ui.spinner();
            if theme::outline_button(ui, "Cancel", 28.0).clicked() {
                actions.push(UiAction::CancelMix);
            }
        } else if ui
            .add_enabled_ui(range_valid && ui_state.project.mix_settings.validate().is_ok(), |ui| {
                theme::primary_button(ui, "Analyze Mix", 28.0)
            })
            .inner
            .clicked()
        {
            actions.push(UiAction::AnalyzeMix);
        }
        if ui_state.mix_applied_flag && theme::outline_button(ui, "Reset Mix", 28.0).clicked() {
            actions.push(UiAction::ResetMix);
        }
        if !ui_state.mix_message_text.is_empty() {
            ui.label(theme::text_regular(
                &ui_state.mix_message_text,
                11.5,
                theme::TEXT_MUTED,
            ));
        }
    });

    if let Some(report) = ui_state.mix_report_state.clone() {
        ui.add_space(6.0);
        show_mix_metrics_card(
            ui,
            &report.master,
            None,
            report.sample_rate,
            "Measured Mix Output",
        );

        if !report.tracks.is_empty() {
            ui.collapsing(format!("Measured Tracks ({})", report.tracks.len()), |ui| {
                for tr in &report.tracks {
                    let peak = format_opt_metric(tr.metrics.peak_db, |v| format!("{v:.1} dBFS"));
                    let lufs =
                        format_opt_metric(tr.metrics.loudness_lufs, |v| format!("{v:.1} LUFS"));
                    let rms =
                        format_opt_metric(tr.metrics.active_rms_db, |v| format!("{v:.1} dBFS"));
                    ui.horizontal(|ui| {
                        ui.label(theme::text_semibold(&tr.name, 11.5, theme::TEXT_PRIMARY));
                        ui.label(theme::text_mono(
                            format!(
                                "Peak {peak} · Active RMS {rms} · {lufs} · Width {:.0}%",
                                tr.metrics.stereo_width * 100.0
                            ),
                            11.0,
                            theme::TEXT_MUTED,
                        ));
                    });
                }
            });
        }

        if !report.masking.is_empty() {
            ui.collapsing(format!("Spectral Masking ({})", report.masking.len()), |ui| {
                for pair in &report.masking {
                    let left = ui_state
                        .project
                        .find_track(pair.left)
                        .map_or("Track", |t| t.name.as_str());
                    let right = ui_state
                        .project
                        .find_track(pair.right)
                        .map_or("Track", |t| t.name.as_str());
                    let band = BAND_LABELS.get(pair.band).copied().unwrap_or("Band");
                    ui.label(theme::text_regular(
                        format!(
                            "{left} <-> {right} in {band}: {:.0}% overlap ({} windows)",
                            pair.overlap * 100.0,
                            pair.windows
                        ),
                        11.5,
                        ACCENT_AMBER,
                    ));
                }
            });
        }

        if !report.notes.is_empty() {
            for note in &report.notes {
                ui.label(theme::text_regular(note, 11.0, theme::TEXT_MUTED));
            }
        }

        ui.add_space(4.0);
        ui.label(theme::text_semibold(
            format!("{} suggestions available", report.suggestions.len()),
            12.0,
            ACCENT_BLUE,
        ));
        egui::ScrollArea::vertical().max_height(170.0).show(ui, |ui| {
            for (i, sug) in report.suggestions.iter().enumerate() {
                let target_locks = sug.track.map_or(ui_state.project.master_mix_locks, |tid| {
                    ui_state
                        .project
                        .find_track(tid)
                        .map_or_else(Default::default, |t| t.mix_locks)
                });
                let is_locked = sug.change.locked(target_locks);
                let mut sel = ui_state.mix_selected_indices.contains(&i) && !is_locked;
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(!is_locked, egui::Checkbox::new(&mut sel, &sug.title))
                        .changed()
                    {
                        if sel {
                            ui_state.mix_selected_indices.insert(i);
                        } else {
                            ui_state.mix_selected_indices.remove(&i);
                        }
                    }
                    if is_locked {
                        ui.label(theme::text_semibold("Locked", 10.5, ACCENT_AMBER));
                    }
                });
                ui.label(theme::text_regular(
                    format!("   {}", sug.reason),
                    11.0,
                    theme::TEXT_MUTED,
                ));
            }
        });

        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if theme::active_pill_button(ui, "Suggested A", ui_state.mix_preview_processed, 26.0)
                .clicked()
            {
                ui_state.mix_preview_processed = true;
                if ui_state.mix_previewing {
                    actions.push(UiAction::PreviewMix { processed: true });
                }
            }
            if theme::active_pill_button(ui, "Original B", !ui_state.mix_preview_processed, 26.0)
                .clicked()
            {
                ui_state.mix_preview_processed = false;
                if ui_state.mix_previewing {
                    actions.push(UiAction::PreviewMix { processed: false });
                }
            }
            if ui_state.mix_previewing {
                if theme::active_pill_button(ui, "Stop Preview", true, 28.0).clicked() {
                    actions.push(UiAction::StopMixPreview);
                }
            } else if theme::outline_button(ui, "Preview Mix", 28.0).clicked() {
                actions.push(UiAction::PreviewMix {
                    processed: ui_state.mix_preview_processed,
                });
            }
            if ui
                .add_enabled_ui(!ui_state.mix_selected_indices.is_empty(), |ui| {
                    theme::primary_button(ui, "Apply Suggestions", 28.0)
                })
                .inner
                .clicked()
            {
                actions.push(UiAction::ApplyMix {
                    selected: ui_state.mix_selected_indices.iter().copied().collect(),
                });
            }
        });
    }
}

fn show_reference_track_panel(
    ui: &mut egui::Ui,
    ui_state: &mut DawUi,
    actions: &mut Vec<UiAction>,
    for_master: bool,
) {
    let audio_clips: Vec<(Uuid, String)> = ui_state
        .project
        .tracks
        .iter()
        .flat_map(|track| {
            track
                .clips
                .iter()
                .filter(|clip| matches!(clip.content, ClipContent::Audio { .. }))
                .map(move |clip| (clip.id, format!("{} · {}", track.name, clip.name)))
        })
        .collect();

    let (ref_profile, mut match_strength) = if for_master {
        (
            ui_state.project.master_settings.reference.clone(),
            ui_state.project.master_settings.match_strength,
        )
    } else {
        (
            ui_state.project.auto_mix_settings.reference.clone(),
            ui_state.project.auto_mix_settings.match_strength,
        )
    };
    let baseline_metrics: Option<MixMetrics> = if for_master {
        ui_state.master_preview().map(|p| p.baseline.metrics.clone())
    } else {
        ui_state
            .auto_mix_preview()
            .map(|p| p.baseline.master.clone())
            .or_else(|| ui_state.mix_report().map(|r| r.master.clone()))
    };

    theme::inner_card_frame().show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(theme::text_semibold(
                "Reference Track",
                12.0,
                theme::TEXT_PRIMARY,
            ));
            let busy = ui_state.reference_pending_flag;
            if ui
                .add_enabled_ui(!busy, |ui| {
                    theme::outline_button(ui, "Load Reference...", 26.0).clicked()
                })
                .inner
            {
                actions.push(UiAction::LoadReferenceTrack { for_master });
            }

            let clip_hint = if audio_clips.is_empty() {
                "No Audio Clips"
            } else {
                "Use Clip..."
            };
            ui.add_enabled_ui(!busy && !audio_clips.is_empty(), |ui| {
                egui::ComboBox::from_id_salt(("reference_clip_cb", for_master))
                    .width(128.0)
                    .selected_text(clip_hint)
                    .show_ui(ui, |ui| {
                        for (clip_id, label) in &audio_clips {
                            if ui.selectable_label(false, label).clicked() {
                                actions.push(UiAction::AnalyzeClipAsReference {
                                    clip: *clip_id,
                                    for_master,
                                });
                            }
                        }
                    });
            });

            if ref_profile.is_some()
                && !busy
                && theme::outline_button(ui, "Clear", 26.0).clicked()
            {
                actions.push(UiAction::ClearReferenceTrack { for_master });
            }
            if busy {
                ui.add(egui::Spinner::new().size(14.0));
            }
            if !ui_state.reference_message_text.is_empty() {
                ui.label(theme::text_regular(
                    &ui_state.reference_message_text,
                    11.0,
                    theme::TEXT_SECONDARY,
                ));
            }
        });

        ui.horizontal_wrapped(|ui| {
            ui.label(theme::text_regular(
                "Match Strength:",
                11.5,
                theme::TEXT_SECONDARY,
            ));
            let mut pct = (match_strength * 100.0).round().clamp(0.0, 100.0);
            let resp = ui.add(
                egui::Slider::new(&mut pct, 0.0..=100.0)
                    .suffix("%")
                    .max_decimals(0),
            );
            if resp.drag_started() || (resp.changed() && !resp.dragged()) {
                ui_state.checkpoint();
            }
            if resp.changed() {
                match_strength = (pct / 100.0).clamp(0.0, 1.0);
                if for_master {
                    ui_state.project.master_settings.match_strength = match_strength;
                } else {
                    ui_state.project.auto_mix_settings.match_strength = match_strength;
                }
                ui_state.project_changed();
                actions.push(UiAction::ProjectChanged);
            }
        });

        if let Some(reference) = &ref_profile {
            use crate::reference_audition::ReferenceSide;
            let comparison = ui_state.reference_comparison.filter(|state| state.for_master == for_master);
            ui.horizontal_wrapped(|ui| {
                let label = match comparison.and_then(|state| state.playing) {
                    Some((ReferenceSide::Mix, _)) => "Listen to B · Reference",
                    Some((ReferenceSide::Reference, _)) => "Listen to A · Mix",
                    None => "Compare at matched loudness",
                };
                let preparing = comparison.is_some_and(|state| state.playing.is_none());
                if ui.add_enabled(!preparing && !ui_state.reference_pending_flag && reference.source_path.is_some(), egui::Button::new(label))
                    .on_hover_text("Loop the same elapsed range while switching between the mix and the reference. Uses the timeline loop when set, for up to 30 seconds.")
                    .clicked()
                {
                    actions.push(UiAction::CompareReference { for_master });
                }
                if let Some(state) = comparison {
                    if theme::outline_button(ui, "Stop comparison", 26.0).clicked() {
                        actions.push(UiAction::StopReferenceComparison);
                    }
                    match state.playing {
                        Some((side, lufs)) => {
                            let side = if side == ReferenceSide::Mix { "A · Mix" } else { "B · Reference" };
                            ui.label(format!("{side} · {lufs:.1} LUFS"));
                        }
                        None => {
                            ui.add(egui::Spinner::new().size(14.0));
                            ui.label("Preparing comparison…");
                        }
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(theme::text_semibold(&reference.name, 11.5, ACCENT_BLUE));
                ui.label(theme::text_regular(
                    format!(
                        "{} Hz · {:.1}s",
                        reference.source_sample_rate, reference.duration_seconds
                    ),
                    11.0,
                    theme::TEXT_SECONDARY,
                ));
                ui.label(theme::text_regular(
                    format!(
                        "LUFS: {} · Peak: {} · True Peak: {} · Crest: {} · Width: {:.0}%",
                        format_opt_metric(reference.metrics.loudness_lufs, |v| format!("{v:.1}")),
                        format_opt_metric(reference.metrics.peak_db, |v| format!("{v:.1} dB")),
                        format_opt_metric(reference.estimated_true_peak_db, |v| {
                            format!("{v:.1} dBTP")
                        }),
                        format_opt_metric(reference.metrics.crest_db, |v| format!("{v:.1} dB")),
                        reference.metrics.stereo_width * 100.0,
                    ),
                    11.0,
                    theme::TEXT_PRIMARY,
                ));
            });

            ui.horizontal(|ui| {
                ui.label(theme::text_semibold(
                    "8-Band Spectrum:",
                    10.5,
                    theme::TEXT_SECONDARY,
                ));
                ui.label(theme::text_regular("Ref", 10.5, ACCENT_BLUE));
                if baseline_metrics.is_some() {
                    ui.label(theme::text_regular("Baseline", 10.5, ACCENT_AMBER));
                }
            });

            let chart_w = ui.available_width().max(260.0);
            let (rect, _) = ui.allocate_exact_size(Vec2::new(chart_w, 60.0), Sense::hover());
            let painter = ui.painter_at(rect);
            painter.rect_stroke(
                rect,
                CornerRadius::same(4),
                Stroke::new(1.0_f32, theme::BORDER_SUBTLE),
                StrokeKind::Inside,
            );
            let max_energy = reference
                .metrics
                .bands
                .iter()
                .chain(baseline_metrics.iter().flat_map(|b| b.bands.iter()))
                .copied()
                .fold(0.25_f32, f32::max);
            let inner = rect.shrink2(Vec2::new(6.0, 4.0));
            let col_w = inner.width() / 8.0;
            let bar_area_h = (inner.height() - 14.0).max(16.0);
            let base_y = inner.top() + bar_area_h;

            const SHORT_BAND_LABELS: [&str; 8] = [
                "<80", "80–200", "200–500", "500–1.2k", "1.2–3k", "3–6k", "6–12k", "12k+",
            ];
            for (idx, short_label) in SHORT_BAND_LABELS.iter().enumerate() {
                let col_x = inner.left() + col_w * idx as f32;
                let ref_norm = (reference.metrics.bands[idx] / max_energy).clamp(0.0, 1.0);
                let ref_h = (ref_norm * bar_area_h).max(2.0);
                let bar_w = if baseline_metrics.is_some() {
                    (col_w * 0.32).max(4.0)
                } else {
                    (col_w * 0.56).max(6.0)
                };
                let cx = col_x + col_w * 0.5;
                let ref_rect = if baseline_metrics.is_some() {
                    Rect::from_min_max(
                        Pos2::new(cx - bar_w - 1.5, base_y - ref_h),
                        Pos2::new(cx - 1.5, base_y),
                    )
                } else {
                    Rect::from_min_max(
                        Pos2::new(cx - bar_w * 0.5, base_y - ref_h),
                        Pos2::new(cx + bar_w * 0.5, base_y),
                    )
                };
                painter.rect_filled(ref_rect, CornerRadius::same(2), ACCENT_BLUE);

                if let Some(baseline) = &baseline_metrics {
                    let mix_norm = (baseline.bands[idx] / max_energy).clamp(0.0, 1.0);
                    let mix_h = (mix_norm * bar_area_h).max(2.0);
                    let mix_rect = Rect::from_min_max(
                        Pos2::new(cx + 1.5, base_y - mix_h),
                        Pos2::new(cx + 1.5 + bar_w, base_y),
                    );
                    painter.rect_filled(mix_rect, CornerRadius::same(2), ACCENT_AMBER);
                }

                painter.text(
                    Pos2::new(cx, inner.bottom() - 1.0),
                    Align2::CENTER_BOTTOM,
                    *short_label,
                    theme::font_regular(9.0),
                    theme::TEXT_MUTED,
                );
                let _ = BAND_LABELS[idx];
            }
        }
    });
    ui.add_space(4.0);
}

fn show_auto_mix_tab(ui: &mut egui::Ui, ui_state: &mut DawUi, actions: &mut Vec<UiAction>) {
    let locked_ui = ui_state.auto_mix_pending_flag || ui_state.auto_mix_previewing_flag;
    ui.add_enabled_ui(!locked_ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(theme::text_regular("Section Scope:", 11.5, theme::TEXT_SECONDARY));
            let sec_label = ui_state
                .project
                .auto_mix_settings
                .section
                .and_then(|id| ui_state.project.sections.iter().find(|s| s.id == id))
                .map_or_else(|| "Mix Assistant Range".to_string(), |s| s.name.clone());
            let sections: Vec<(Uuid, String)> = ui_state
                .project
                .sections
                .iter()
                .map(|s| (s.id, s.name.clone()))
                .collect();
            let mut picked_section = ui_state.project.auto_mix_settings.section;
            let mut section_changed = false;
            egui::ComboBox::from_id_salt("auto_mix_section_combo")
                .selected_text(sec_label)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(picked_section.is_none(), "Mix Assistant Range")
                        .clicked()
                    {
                        picked_section = None;
                        section_changed = true;
                    }
                    for (id, name) in &sections {
                        if ui
                            .selectable_label(picked_section == Some(*id), name)
                            .clicked()
                        {
                            picked_section = Some(*id);
                            section_changed = true;
                        }
                    }
                });
            if section_changed {
                ui_state.checkpoint();
                ui_state.project.auto_mix_settings.section = picked_section;
                ui_state.project_changed();
                actions.push(UiAction::ProjectChanged);
            }

            ui.label(theme::text_regular("Styles:", 11.5, theme::TEXT_SECONDARY));
            for s in AutoMixStyle::ALL {
                ui.label(theme::text_semibold(s.label(), 11.5, ACCENT_BLUE));
            }
        });
        ui.add_space(4.0);
        show_reference_track_panel(ui, ui_state, actions, false);
    });

    let (eff_start, eff_len) = ui_state
        .project
        .auto_mix_settings
        .section
        .and_then(|id| ui_state.project.sections.iter().find(|s| s.id == id))
        .map_or(
            (
                ui_state.project.mix_settings.start_beat,
                ui_state.project.mix_settings.length_beats,
            ),
            |s| (s.start_beat, s.length_beats),
        );
    let (seconds, range_valid, err) = assistant_time_window(&ui_state.project, eff_start, eff_len);
    let lock_count = {
        let m = ui_state.project.master_mix_locks;
        usize::from(m.gain)
            + usize::from(m.eq)
            + usize::from(m.compression)
            + usize::from(m.pan)
            + ui_state
                .project
                .tracks
                .iter()
                .map(|t| {
                    usize::from(t.mix_locks.gain)
                        + usize::from(t.mix_locks.eq)
                        + usize::from(t.mix_locks.compression)
                        + usize::from(t.mix_locks.pan)
                })
                .sum::<usize>()
    };
    ui.horizontal(|ui| {
        ui.label(theme::text_mono(
            format!("Window: {seconds:.1} s · Protected Locks: {lock_count}"),
            11.0,
            if range_valid {
                theme::TEXT_MUTED
            } else {
                theme::PLAYHEAD_RED
            },
        ));
    });
    if let Some(msg) = err {
        ui.label(theme::text_regular(msg, 11.0, theme::PLAYHEAD_RED));
    }

    ui.add_space(4.0);
    ui.horizontal(|ui| {
        if ui_state.auto_mix_pending_flag {
            ui.spinner();
            if theme::outline_button(ui, "Cancel", 28.0).clicked() {
                actions.push(UiAction::CancelAutoMix);
            }
        } else if ui
            .add_enabled_ui(range_valid, |ui| theme::primary_button(ui, "Generate Auto-Mix", 28.0))
            .inner
            .clicked()
        {
            actions.push(UiAction::GenerateAutoMix);
        }
        if ui_state.auto_mix_previewing_flag {
            if theme::outline_button(ui, "Dry (Original)", 28.0).clicked() {
                actions.push(UiAction::PreviewAutoMix { candidate: None });
            }
            if theme::outline_button(ui, "Stop Preview", 28.0).clicked() {
                actions.push(UiAction::StopAutoMixPreview);
            }
        }
    });

    if !ui_state.auto_mix_message_text.is_empty() {
        ui.add_space(4.0);
        ui.label(theme::text_regular(
            &ui_state.auto_mix_message_text,
            11.5,
            theme::TEXT_MUTED,
        ));
    }

    if let Some(preview) = ui_state.auto_mix_preview_state.clone() {
        ui.add_space(6.0);
        ui.collapsing("Baseline Mix Metrics", |ui| {
            show_mix_metrics_card(
                ui,
                &preview.baseline.master,
                None,
                preview.baseline.sample_rate,
                "Before Auto-Mix",
            );
        });
        egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
            for (idx, cand) in preview.candidates.iter().enumerate() {
                egui::Frame::new()
                    .fill(theme::SURFACE_WHITE)
                    .stroke(Stroke::new(1.0_f32, theme::BORDER_SUBTLE))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(theme::text_bold(
                                format!(
                                    "{} · Score {:.0}/100 ({} changes)",
                                    cand.style.label(),
                                    cand.score.total,
                                    cand.changes.len()
                                ),
                                12.0,
                                theme::TEXT_PRIMARY,
                            ));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if theme::primary_button(ui, "Apply", 24.0).clicked() {
                                        actions.push(UiAction::ApplyAutoMix { candidate: idx });
                                    }
                                    let is_previewing_this = ui_state.auto_mix_previewing_flag
                                        && ui_state.auto_mix_preview_candidate == Some(idx);
                                    if is_previewing_this {
                                        if theme::active_pill_button(
                                            ui,
                                            "Stop Preview",
                                            true,
                                            24.0,
                                        )
                                        .clicked()
                                        {
                                            actions.push(UiAction::StopAutoMixPreview);
                                        }
                                    } else if theme::outline_button(ui, "Preview", 24.0).clicked() {
                                        actions.push(UiAction::PreviewAutoMix {
                                            candidate: Some(idx),
                                        });
                                    }
                                },
                            );
                        });
                        ui.label(theme::text_mono(
                            format!(
                                "Headroom {:.0} · Masking {:.0} · Dynamics {:.0} · Phase {:.0} · Intent {:.0}",
                                cand.score.headroom,
                                cand.score.masking,
                                cand.score.dynamics,
                                cand.score.phase,
                                cand.score.intent
                            ),
                            10.5,
                            theme::TEXT_SECONDARY,
                        ));
                        for reason in &cand.reasons {
                            ui.label(theme::text_regular(
                                format!("• {reason}"),
                                11.0,
                                theme::TEXT_MUTED,
                            ));
                        }
                        if !cand.sections.is_empty() {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(theme::text_regular(
                                    "Sections:",
                                    10.5,
                                    theme::TEXT_MUTED,
                                ));
                                for sec in &cand.sections {
                                    ui.label(theme::text_mono(
                                        format!("{} ({:.0})", sec.name, sec.score.total),
                                        10.5,
                                        ACCENT_BLUE,
                                    ));
                                }
                            });
                        }
                    });
                ui.add_space(6.0);
            }
        });
    }
}

fn show_master_locks_section(ui: &mut egui::Ui, ui_state: &mut DawUi, actions: &mut Vec<UiAction>) {
    ui.collapsing("Master Chain Locks", |ui| {
        let mut locks = ui_state.project.master_settings.locks;
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            changed |= ui.checkbox(&mut locks.gain, "Gain").changed();
            changed |= ui.checkbox(&mut locks.eq, "EQ").changed();
            changed |= ui.checkbox(&mut locks.compression, "Compression").changed();
            changed |= ui.checkbox(&mut locks.saturation, "Saturation").changed();
            changed |= ui.checkbox(&mut locks.stereo, "Stereo Width").changed();
            changed |= ui.checkbox(&mut locks.limiter, "Limiter").changed();
        });
        if changed {
            ui_state.checkpoint();
            ui_state.project.master_settings.locks = locks;
            ui_state.project_changed();
            actions.push(UiAction::ProjectChanged);
        }
        let mix_locks = ui_state.project.master_mix_locks;
        if mix_locks.gain || mix_locks.eq || mix_locks.compression || mix_locks.pan {
            ui.label(theme::text_regular(
                "Note: Master Mix Locks in the Mix tab / Inspector also protect matching stages.",
                10.5,
                theme::TEXT_MUTED,
            ));
        }
    });
}

fn show_master_assistant_tab(ui: &mut egui::Ui, ui_state: &mut DawUi, actions: &mut Vec<UiAction>) {
    let locked_ui = ui_state.master_pending_flag || ui_state.master_previewing;
    ui.add_enabled_ui(!locked_ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            for t in MasterTarget::ALL {
                let lbl = format!("{} ({:.0} LUFS)", t.label(), t.target_lufs());
                if theme::active_pill_button(
                    ui,
                    &lbl,
                    ui_state.project.master_settings.target == t,
                    26.0,
                )
                .clicked()
                {
                    ui_state.checkpoint();
                    ui_state.project.master_settings.target = t;
                    ui_state.project_changed();
                    actions.push(UiAction::ProjectChanged);
                }
            }
        });
        let mut settings = ui_state.project.master_settings.clone();
        let mut changed = assistant_bar_range_row(
            ui,
            &ui_state.project,
            &mut settings.start_beat,
            &mut settings.length_beats,
        );
        ui.horizontal_wrapped(|ui| {
            changed |= ui
                .checkbox(&mut settings.saturation, "Harmonic Saturation")
                .changed();
            changed |= ui
                .checkbox(&mut settings.stereo_control, "Stereo Width Control")
                .changed();
        });
        if changed {
            ui_state.checkpoint();
            ui_state.project.master_settings = settings;
            ui_state.project_changed();
            actions.push(UiAction::ProjectChanged);
        }
        show_master_locks_section(ui, ui_state, actions);
        ui.add_space(4.0);
        show_reference_track_panel(ui, ui_state, actions, true);
    });

    ui.add_space(6.0);
    let (_, range_valid, _) = assistant_time_window(
        &ui_state.project,
        ui_state.project.master_settings.start_beat,
        ui_state.project.master_settings.length_beats,
    );
    ui.horizontal_wrapped(|ui| {
        if ui_state.master_pending_flag {
            ui.spinner();
            if theme::outline_button(ui, "Cancel", 28.0).clicked() {
                actions.push(UiAction::CancelMaster);
            }
        } else {
            if ui
                .add_enabled_ui(range_valid, |ui| {
                    theme::outline_button(ui, "Analyze Master", 28.0)
                })
                .inner
                .clicked()
            {
                actions.push(UiAction::AnalyzeMaster);
            }
            if ui
                .add_enabled_ui(range_valid, |ui| theme::primary_button(ui, "Auto-Master", 28.0))
                .inner
                .clicked()
            {
                actions.push(UiAction::GenerateAutoMaster);
            }
        }
        if ui_state.master_previewing {
            if theme::outline_button(ui, "Dry (Before)", 28.0).clicked() {
                actions.push(UiAction::PreviewMaster {
                    candidate: None,
                    selected: Vec::new(),
                });
            }
            if theme::outline_button(ui, "Stop Preview", 28.0).clicked() {
                actions.push(UiAction::StopMasterPreview);
            }
        }
        if ui_state.master_applied_flag && theme::outline_button(ui, "Reset Master", 28.0).clicked()
        {
            actions.push(UiAction::ResetMaster);
        }
        if !ui_state.master_message_text.is_empty() {
            ui.label(theme::text_regular(
                &ui_state.master_message_text,
                11.5,
                theme::TEXT_MUTED,
            ));
        }
    });

    if let Some(preview) = ui_state.master_preview_state.clone() {
        ui.add_space(6.0);
        show_mix_metrics_card(
            ui,
            &preview.baseline.metrics,
            preview.baseline.estimated_true_peak_db,
            MASTER_SAMPLE_RATE,
            "Baseline (Before Master)",
        );
        for note in &preview.baseline.notes {
            ui.label(theme::text_regular(note, 11.0, theme::TEXT_MUTED));
        }
        ui.add_space(6.0);
        egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
            for (idx, cand) in preview.candidates.iter().enumerate() {
                let selected_this = ui_state.master_selected_candidate == idx;
                let border_color = if selected_this {
                    ACCENT_BLUE
                } else {
                    theme::BORDER_SUBTLE
                };
                egui::Frame::new()
                    .fill(theme::SURFACE_WHITE)
                    .stroke(Stroke::new(1.0_f32, border_color))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            let hdr = format!(
                                "{} · Score {:.0}/100 (Target {:.0} LUFS)",
                                cand.target.label(),
                                cand.score,
                                cand.target.target_lufs()
                            );
                            if ui
                                .selectable_label(
                                    selected_this,
                                    theme::text_bold(hdr, 12.0, theme::TEXT_PRIMARY),
                                )
                                .clicked()
                            {
                                ui_state.master_selected_candidate = idx;
                                ui_state.master_selected_changes =
                                    (0..cand.changes.len()).collect();
                            }
                            if ui_state.master_previewing && selected_this {
                                if theme::active_pill_button(ui, "Stop Preview", true, 24.0)
                                    .clicked()
                                {
                                    actions.push(UiAction::StopMasterPreview);
                                }
                            } else if theme::outline_button(ui, "Preview", 24.0).clicked() {
                                if !selected_this {
                                    ui_state.master_selected_candidate = idx;
                                    ui_state.master_selected_changes =
                                        (0..cand.changes.len()).collect();
                                }
                                actions.push(UiAction::PreviewMaster {
                                    candidate: Some(idx),
                                    selected: ui_state
                                        .master_selected_changes
                                        .iter()
                                        .copied()
                                        .collect(),
                                });
                            }
                            if theme::primary_button(ui, "Apply Selected", 24.0).clicked() {
                                if !selected_this {
                                    ui_state.master_selected_candidate = idx;
                                    ui_state.master_selected_changes =
                                        (0..cand.changes.len()).collect();
                                }
                                actions.push(UiAction::ApplyMaster {
                                    candidate: idx,
                                    selected: ui_state
                                        .master_selected_changes
                                        .iter()
                                        .copied()
                                        .collect(),
                                });
                            }
                            if theme::outline_button(ui, "Auto-Apply All", 24.0).clicked() {
                                actions.push(UiAction::ApplyAutoMaster { candidate: idx });
                            }
                        });

                        if selected_this {
                            ui.add_space(4.0);
                            show_mix_metrics_card(
                                ui,
                                &cand.report.metrics,
                                cand.report.estimated_true_peak_db,
                                cand.report.sample_rate,
                                "Projected Master Output",
                            );
                            for reason in &cand.reasons {
                                ui.label(theme::text_regular(
                                    format!("• {reason}"),
                                    11.0,
                                    theme::TEXT_MUTED,
                                ));
                            }
                            for note in &cand.report.notes {
                                ui.label(theme::text_regular(note, 10.5, ACCENT_GREEN));
                            }
                            if !cand.changes.is_empty() {
                                ui.add_space(4.0);
                                ui.indent(("master_cand_changes", idx), |ui| {
                                    for (change_idx, ch) in cand.changes.iter().enumerate() {
                                        let is_locked = ch.change.locked(&ui_state.project);
                                        let mut checked = !is_locked
                                            && ui_state
                                                .master_selected_changes
                                                .contains(&change_idx);
                                        ui.horizontal(|ui| {
                                            if ui
                                                .add_enabled(
                                                    !is_locked,
                                                    egui::Checkbox::new(
                                                        &mut checked,
                                                        format!("{} — {}", ch.title, ch.reason),
                                                    ),
                                                )
                                                .changed()
                                            {
                                                if checked {
                                                    ui_state
                                                        .master_selected_changes
                                                        .insert(change_idx);
                                                } else {
                                                    ui_state
                                                        .master_selected_changes
                                                        .remove(&change_idx);
                                                }
                                            }
                                            if is_locked {
                                                ui.label(theme::text_semibold(
                                                    "Locked",
                                                    10.5,
                                                    ACCENT_AMBER,
                                                ));
                                            }
                                        });
                                    }
                                });
                            }
                        }
                    });
                ui.add_space(6.0);
            }
        });
    }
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
