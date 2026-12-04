use std::collections::BTreeSet;

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, Margin, Pos2, Rect, Sense, Stroke, StrokeKind, Ui,
    Vec2,
};
use uuid::Uuid;

use crate::auto_mix::{AutoMixCandidate, AutoMixStyle};
use crate::automation::AutomationTarget;
use crate::master_assistant::{MasterCandidate, MasterTarget};
use crate::mix_assistant::{
    BAND_LABELS, MAX_ANALYSIS_SECONDS, MixChange, MixLocks, MixMetrics, MixSuggestion,
};
use crate::model::{ClipContent, Project, TrackKind};
use crate::phosphor::regular as icons;
use crate::theme::{
    self, ACCENT_AMBER, ACCENT_BLUE, ACCENT_BLUE_SOFT, BORDER_SUBTLE, SURFACE_SUBTLE,
    SURFACE_WHITE, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};
use crate::ui::{AssistantModal, AudioView, DawUi, UiAction};

pub(super) fn show(
    state: &mut DawUi,
    ctx: &egui::Context,
    audio: &AudioView,
    actions: &mut Vec<UiAction>,
) {
    let viewport = ctx.content_rect();
    let has_report = match state.assistant_modal {
        AssistantModal::Mix => state.mix_report_state.is_some(),
        AssistantModal::AutoMix => state.auto_mix_preview_state.is_some(),
        AssistantModal::Master => state.master_preview_state.is_some(),
        AssistantModal::None => false,
    };
    let preferred_height = if has_report { 740.0 } else { 455.0 };
    let size = Vec2::new(
        (viewport.width() - 32.0).clamp(1.0, 980.0),
        (viewport.height() - 32.0).clamp(1.0, preferred_height),
    );
    let modal = egui::Modal::new(egui::Id::new("mix_master_assistant"))
        .frame(theme::main_card_frame())
        .backdrop_color(Color32::from_rgba_unmultiplied(15, 23, 42, 62))
        .show(ctx, |ui| {
            ui.set_width(size.x);
            ui.set_height(size.y);
            let controls = &mut ui.visuals_mut().widgets;
            controls.inactive.bg_fill = SURFACE_SUBTLE;
            controls.inactive.weak_bg_fill = SURFACE_SUBTLE;
            controls.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
            controls.inactive.corner_radius = CornerRadius::same(7);
            header(ui, state, actions);

            egui::TopBottomPanel::bottom("assistant_action_bar")
                .resizable(false)
                .show_separator_line(false)
                .frame(egui::Frame::new().inner_margin(Margin::symmetric(16, 12)))
                .show_inside(ui, |ui| footer(ui, state, audio, actions));

            let page = state.assistant_modal;
            let body = ui.available_size();
            egui::Frame::new()
                .fill(theme::BG_CANVAS)
                .inner_margin(Margin::same(14))
                .show(ui, |ui| {
                    ui.set_height((body.y - 28.0).max(1.0));
                    egui::ScrollArea::vertical()
                        .id_salt(("assistant_body", page as u8))
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            let width = ui.available_width();
                            if width >= 710.0 {
                                let setup_width = 282.0;
                                let gap = 14.0;
                                ui.horizontal_top(|ui| {
                                    ui.spacing_mut().item_spacing.x = gap;
                                    ui.allocate_ui_with_layout(
                                        Vec2::new(setup_width, 0.0),
                                        egui::Layout::top_down(Align::Min),
                                        |ui| {
                                            ui.set_width(setup_width);
                                            setup(ui, state, audio, actions);
                                        },
                                    );
                                    let review_width = width - setup_width - gap;
                                    ui.allocate_ui_with_layout(
                                        Vec2::new(review_width, 0.0),
                                        egui::Layout::top_down(Align::Min),
                                        |ui| {
                                            ui.set_width(review_width);
                                            review(ui, state);
                                        },
                                    );
                                });
                            } else {
                                setup(ui, state, audio, actions);
                                ui.add_space(10.0);
                                review(ui, state);
                            }
                        });
                });
        });

    if modal.should_close() {
        stop_preview(state, actions);
        state.assistant_modal = AssistantModal::None;
    }
}

fn header(ui: &mut Ui, state: &mut DawUi, actions: &mut Vec<UiAction>) {
    egui::Frame::new()
        .inner_margin(Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                if ui.available_width() >= 330.0 {
                    egui::Frame::new()
                        .fill(ACCENT_BLUE_SOFT)
                        .corner_radius(9)
                        .inner_margin(Margin::same(7))
                        .show(ui, |ui| {
                            ui.label(theme::text_regular(icons::SPARKLE, 19.0, ACCENT_BLUE))
                        });
                }
                ui.label(theme::text_bold(
                    "Mix & Master Assistant",
                    20.0,
                    TEXT_PRIMARY,
                ));
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if button(ui, icons::X, false, true)
                        .on_hover_text("Close Assistant")
                        .clicked()
                    {
                        ui.close();
                    }
                });
            });
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                for (mode, title) in [
                    (AssistantModal::Mix, "Mix Assistant"),
                    (AssistantModal::AutoMix, "Auto Mix"),
                    (AssistantModal::Master, "Master Assistant"),
                ] {
                    let active = state.assistant_modal == mode;
                    if ui
                        .add(
                            egui::Button::new(theme::text_semibold(
                                title,
                                12.5,
                                if active { ACCENT_BLUE } else { TEXT_SECONDARY },
                            ))
                            .fill(if active {
                                ACCENT_BLUE_SOFT
                            } else {
                                SURFACE_WHITE
                            })
                            .stroke(Stroke::new(
                                1.0_f32,
                                if active {
                                    theme::ACCENT_BLUE_BORDER
                                } else {
                                    BORDER_SUBTLE
                                },
                            ))
                            .min_size(Vec2::new(0.0, 30.0))
                            .corner_radius(8),
                        )
                        .clicked()
                        && !active
                    {
                        stop_preview(state, actions);
                        state.assistant_modal = mode;
                    }
                }
            });
        });
}

fn stop_preview(state: &DawUi, actions: &mut Vec<UiAction>) {
    match state.assistant_modal {
        AssistantModal::Mix if state.mix_previewing => actions.push(UiAction::StopMixPreview),
        AssistantModal::AutoMix if state.auto_mix_previewing_flag => {
            actions.push(UiAction::StopAutoMixPreview)
        }
        AssistantModal::Master if state.master_previewing => {
            actions.push(UiAction::StopMasterPreview)
        }
        _ => {}
    }
}

fn button(ui: &mut Ui, text: &str, primary: bool, enabled: bool) -> egui::Response {
    let text_color = match (primary, enabled) {
        (true, true) => Color32::WHITE,
        (false, true) => TEXT_PRIMARY,
        (_, false) => TEXT_MUTED,
    };
    ui.scope(|ui| {
        let visuals = &mut ui.visuals_mut().widgets;
        visuals.inactive.weak_bg_fill = if primary && enabled {
            ACCENT_BLUE
        } else {
            SURFACE_WHITE
        };
        visuals.hovered.weak_bg_fill = if primary {
            theme::ACCENT_BLUE_HOVER
        } else {
            ACCENT_BLUE_SOFT
        };
        visuals.active.weak_bg_fill = visuals.hovered.weak_bg_fill;
        visuals.inactive.bg_stroke = Stroke::new(
            1.0_f32,
            if primary && enabled {
                ACCENT_BLUE
            } else {
                BORDER_SUBTLE
            },
        );
        ui.add_enabled(
            enabled,
            egui::Button::new(theme::text_semibold(text, 12.0, text_color))
                .corner_radius(8)
                .min_size(Vec2::new(30.0, 32.0)),
        )
    })
    .inner
}

fn section_title(ui: &mut Ui, title: &str) {
    ui.label(theme::text_bold(title, 15.0, TEXT_PRIMARY));
}

fn caption(ui: &mut Ui, text: impl Into<String>) {
    ui.label(theme::text_regular(text, 11.5, TEXT_MUTED));
}

fn empty_review(ui: &mut Ui, title: &str, text: &str) {
    theme::inner_card_frame().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.add_space(16.0);
        ui.vertical_centered(|ui| {
            ui.label(theme::text_regular(icons::WAVEFORM, 28.0, ACCENT_BLUE));
            ui.add_space(6.0);
            section_title(ui, title);
            caption(ui, text);
        });
        ui.add_space(16.0);
    });
}

fn settings_blocked(state: &DawUi, audio: &AudioView) -> bool {
    state.mix_pending_flag
        || state.auto_mix_pending_flag
        || state.master_pending_flag
        || state.mix_previewing
        || state.auto_mix_previewing_flag
        || state.master_previewing
        || audio.recording
        || audio.count_in_beats_remaining > 0.0
}

fn setup(ui: &mut Ui, state: &mut DawUi, audio: &AudioView, actions: &mut Vec<UiAction>) {
    theme::inner_card_frame().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.add_enabled_ui(!settings_blocked(state, audio), |ui| {
            match state.assistant_modal {
                AssistantModal::Mix => mix_setup(ui, state, actions),
                AssistantModal::AutoMix => auto_setup(ui, state, actions),
                AssistantModal::Master => master_setup(ui, state, actions),
                AssistantModal::None => {}
            }
        });
    });
}

fn write_settings(state: &mut DawUi, actions: &mut Vec<UiAction>) {
    state.project_changed();
    actions.push(UiAction::ProjectChanged);
}

fn time_window(project: &Project, start: f64, length: f64) -> Result<f64, &'static str> {
    if !start.is_finite() || start < 0.0 || !length.is_finite() || length <= 0.0 {
        return Err("Choose a valid start and length.");
    }
    let seconds = project.seconds_between(start, start + length);
    if seconds <= 0.0 || seconds > MAX_ANALYSIS_SECONDS {
        return Err("Choose a range up to 120 seconds.");
    }
    if project.seconds_at_beat(start + length) > 1200.0 {
        return Err("End the range within the first 20 minutes.");
    }
    Ok(seconds)
}

fn show_duration(ui: &mut Ui, duration: Result<f64, &'static str>) {
    match duration {
        Ok(seconds) => caption(ui, format!("{seconds:.1} s to analyze")),
        Err(error) => {
            ui.label(theme::text_semibold(error, 11.5, ACCENT_AMBER));
        }
    }
}

fn range_fields(ui: &mut Ui, project: &Project, start: &mut f64, length: &mut f64) -> bool {
    let bpb = project.beats_per_bar().max(1.0);
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        ui.vertical(|ui| {
            caption(ui, "Start bar");
            let mut bar = *start / bpb + 1.0;
            if ui
                .add(
                    egui::DragValue::new(&mut bar)
                        .range(1.0..=512.0)
                        .speed(0.1)
                        .max_decimals(2),
                )
                .changed()
            {
                *start = (bar - 1.0) * bpb;
                changed = true;
            }
        });
        ui.vertical(|ui| {
            caption(ui, "Length");
            let mut bars = *length / bpb;
            if ui
                .add(
                    egui::DragValue::new(&mut bars)
                        .range(0.25..=128.0)
                        .speed(0.1)
                        .max_decimals(2)
                        .suffix(" bars"),
                )
                .changed()
            {
                *length = bars * bpb;
                changed = true;
            }
        });
        if let Some([left, right]) = project.loop_region
            && right > left
            && ui.small_button("Use loop").clicked()
        {
            *start = left;
            *length = right - left;
            changed = true;
        }
    });
    show_duration(ui, time_window(project, *start, *length));
    changed
}

fn mix_setup(ui: &mut Ui, state: &mut DawUi, actions: &mut Vec<UiAction>) {
    section_title(ui, "Analysis setup");
    let mut settings = state.project.mix_settings.clone();
    let mut changed = range_fields(
        ui,
        &state.project,
        &mut settings.start_beat,
        &mut settings.length_beats,
    );
    ui.add_space(6.0);
    caption(ui, "Track scope");
    let scope = settings
        .selected_track
        .and_then(|id| state.project.find_track(id))
        .map_or("All tracks", |track| &track.name);
    egui::ComboBox::from_id_salt("mix_scope")
        .width(ui.available_width())
        .truncate()
        .selected_text(scope)
        .show_ui(ui, |ui| {
            changed |= ui
                .selectable_value(&mut settings.selected_track, None, "All tracks")
                .changed();
            for track in &state.project.tracks {
                if track.kind != TrackKind::Idea {
                    changed |= ui
                        .selectable_value(&mut settings.selected_track, Some(track.id), &track.name)
                        .changed();
                }
            }
        });
    ui.add_space(5.0);
    caption(ui, "Target peak");
    changed |= ui
        .add(
            egui::DragValue::new(&mut settings.target_peak_db)
                .range(-24.0..=-1.0)
                .speed(0.1)
                .fixed_decimals(1)
                .suffix(" dBFS"),
        )
        .changed();
    if changed {
        state.checkpoint();
        state.project.mix_settings = settings;
        invalidate_mix_review(state);
        write_settings(state, actions);
    }
    ui.add_space(5.0);
    mix_locks(ui, state, actions);
}

fn invalidate_mix_review(state: &mut DawUi) {
    state.mix_report_state = None;
    state.mix_selected_ids.clear();
    state.auto_mix_preview_state = None;
    state.mix_message_text.clear();
    state.auto_mix_message_text.clear();
}

fn lock_fields(ui: &mut Ui, locks: &mut MixLocks, for_track: bool) -> bool {
    ui.horizontal_wrapped(|ui| {
        let mut changed = ui.checkbox(&mut locks.gain, "Gain").changed();
        changed |= ui.checkbox(&mut locks.eq, "EQ").changed();
        changed |= ui.checkbox(&mut locks.compression, "Compression").changed();
        if for_track {
            changed |= ui.checkbox(&mut locks.pan, "Pan").changed();
        }
        changed
    })
    .inner
}

fn mix_locks(ui: &mut Ui, state: &mut DawUi, actions: &mut Vec<UiAction>) {
    ui.collapsing("Channel protection", |ui| {
        caption(
            ui,
            "Locks protect manual settings. Active gain and pan automation are also protected.",
        );
        let mut locks = state.project.master_mix_locks;
        ui.label(theme::text_semibold("Master", 12.0, TEXT_PRIMARY));
        if lock_fields(ui, &mut locks, false) {
            state.checkpoint();
            state.project.master_mix_locks = locks;
            invalidate_mix_review(state);
            write_settings(state, actions);
        }
        for index in 0..state.project.tracks.len() {
            let track = &state.project.tracks[index];
            if track.kind == TrackKind::Idea {
                continue;
            }
            ui.add_space(4.0);
            ui.label(theme::text_semibold(&track.name, 12.0, TEXT_PRIMARY));
            let mut locks = track.mix_locks;
            if lock_fields(ui, &mut locks, true) {
                state.checkpoint();
                state.project.tracks[index].mix_locks = locks;
                invalidate_mix_review(state);
                write_settings(state, actions);
            }
        }
    });
}

fn auto_range(project: &Project) -> (f64, f64) {
    project
        .auto_mix_settings
        .section
        .and_then(|id| project.sections.iter().find(|section| section.id == id))
        .map_or(
            (
                project.mix_settings.start_beat,
                project.mix_settings.length_beats,
            ),
            |section| (section.start_beat, section.length_beats),
        )
}

fn auto_setup(ui: &mut Ui, state: &mut DawUi, actions: &mut Vec<UiAction>) {
    section_title(ui, "Analysis setup");
    caption(ui, "Song section");
    let mut section = state.project.auto_mix_settings.section;
    let section_name = section
        .and_then(|id| {
            state
                .project
                .sections
                .iter()
                .find(|section| section.id == id)
        })
        .map_or("Mix Assistant range", |section| &section.name);
    let changed = egui::ComboBox::from_id_salt("auto_mix_section")
        .width(ui.available_width())
        .truncate()
        .selected_text(section_name)
        .show_ui(ui, |ui| {
            let mut changed = ui
                .selectable_value(&mut section, None, "Mix Assistant range")
                .changed();
            for span in &state.project.sections {
                changed |= ui
                    .selectable_value(&mut section, Some(span.id), &span.name)
                    .changed();
            }
            changed
        })
        .inner
        .unwrap_or(false);
    if changed {
        state.checkpoint();
        state.project.auto_mix_settings.section = section;
        state.auto_mix_preview_state = None;
        state.auto_mix_message_text.clear();
        write_settings(state, actions);
    }
    let (start, length) = auto_range(&state.project);
    show_duration(ui, time_window(&state.project, start, length));
    ui.add_space(5.0);
    ui.collapsing("Reference track", |ui| {
        show_reference_track_panel(ui, state, actions, false)
    });
    mix_locks(ui, state, actions);
}

fn master_setup(ui: &mut Ui, state: &mut DawUi, actions: &mut Vec<UiAction>) {
    section_title(ui, "Mastering setup");
    let mut settings = state.project.master_settings.clone();
    caption(ui, "Target loudness · LUFS");
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        for target in MasterTarget::ALL {
            let text = format!("{}  {:.0}", target.label(), target.target_lufs());
            changed |= ui
                .selectable_value(&mut settings.target, target, text)
                .on_hover_text(format!("{:.0} LUFS", target.target_lufs()))
                .changed();
        }
    });
    ui.add_space(6.0);
    changed |= range_fields(
        ui,
        &state.project,
        &mut settings.start_beat,
        &mut settings.length_beats,
    );
    ui.add_space(6.0);
    ui.collapsing("Processing options", |ui| {
        changed |= ui
            .checkbox(&mut settings.saturation, "Harmonic saturation")
            .changed();
        changed |= ui
            .checkbox(&mut settings.stereo_control, "Stereo width control")
            .changed();
    });
    ui.collapsing("Master chain protection", |ui| {
        ui.horizontal_wrapped(|ui| {
            changed |= ui.checkbox(&mut settings.locks.gain, "Gain").changed();
            changed |= ui.checkbox(&mut settings.locks.eq, "EQ").changed();
            changed |= ui
                .checkbox(&mut settings.locks.compression, "Compression")
                .changed();
            changed |= ui
                .checkbox(&mut settings.locks.saturation, "Saturation")
                .changed();
            changed |= ui
                .checkbox(&mut settings.locks.stereo, "Stereo width")
                .changed();
            changed |= ui
                .checkbox(&mut settings.locks.limiter, "Limiter")
                .changed();
        });
    });
    if changed {
        state.checkpoint();
        state.project.master_settings = settings;
        state.master_preview_state = None;
        state.master_selected_changes.clear();
        state.master_message_text.clear();
        write_settings(state, actions);
    }
    ui.collapsing("Reference track", |ui| {
        show_reference_track_panel(ui, state, actions, true)
    });
}

fn review(ui: &mut Ui, state: &mut DawUi) {
    match state.assistant_modal {
        AssistantModal::Mix => mix_review(ui, state),
        AssistantModal::AutoMix => auto_review(ui, state),
        AssistantModal::Master => master_review(ui, state),
        AssistantModal::None => {}
    }
}

fn format_metric(value: Option<f32>, format: impl FnOnce(f32) -> String) -> String {
    value.map_or_else(|| "—".into(), format)
}

fn metrics(
    ui: &mut Ui,
    heading: &str,
    measured: &MixMetrics,
    true_peak: Option<f32>,
    baseline: Option<(&MixMetrics, Option<f32>)>,
) {
    const INK: Color32 = Color32::from_rgb(28, 46, 73);
    const SECONDARY: Color32 = Color32::from_rgb(190, 209, 232);
    let (original, original_tp) = baseline.unzip();
    let loudness = |v| format!("{v:.1} LUFS");
    let peak = |v| format!("{v:.1} dBFS");
    let crest = |v| format!("{v:.1} dB");
    let width = |v| format!("{:.0}%", v * 100.0_f32);
    theme::inner_card_frame()
        .fill(INK)
        .stroke(Stroke::NONE)
        .inner_margin(Margin::same(15))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(theme::text_regular(icons::CHART_BAR, 16.0, SECONDARY));
                ui.label(theme::text_bold(heading, 15.0, SURFACE_WHITE));
            });
            ui.add_space(6.0);
            let stats = [
                (
                    "Loudness",
                    format_metric(measured.loudness_lufs, loudness),
                    original.map(|m| format_metric(m.loudness_lufs, loudness)),
                ),
                if let Some(peak) = true_peak {
                    (
                        "Est. true peak",
                        format!("{peak:.1} dBTP"),
                        original.map(|_| {
                            format_metric(original_tp.flatten(), |v| format!("{v:.1} dBTP"))
                        }),
                    )
                } else {
                    (
                        "Sample peak",
                        format_metric(measured.peak_db, peak),
                        original.map(|m| format_metric(m.peak_db, peak)),
                    )
                },
                (
                    "Crest factor",
                    format_metric(measured.crest_db, crest),
                    original.map(|m| format_metric(m.crest_db, crest)),
                ),
                (
                    "Stereo width",
                    width(measured.stereo_width),
                    original.map(|m| width(m.stereo_width)),
                ),
            ];
            let columns = if ui.available_width() >= 475.0 { 4 } else { 2 };
            for row in stats.chunks(columns) {
                ui.columns(columns, |columns| {
                    for (column, (label, value, before)) in columns.iter_mut().zip(row) {
                        column.spacing_mut().item_spacing.y = 2.0;
                        column.label(theme::text_regular(*label, 10.5, SECONDARY));
                        column.label(theme::text_bold(value, 18.0, SURFACE_WHITE));
                        if let Some(before) = before {
                            column.label(theme::text_regular(
                                format!("Before {before}"),
                                10.5,
                                SECONDARY,
                            ));
                        }
                    }
                });
                ui.add_space(4.0);
            }
        });
}

fn mix_review(ui: &mut Ui, state: &mut DawUi) {
    let Some(report) = &state.mix_report_state else {
        empty_review(
            ui,
            "Mix review",
            "Analyze the selected range to see measured levels and suggested mixer changes.",
        );
        return;
    };
    metrics(ui, "Measured mix", &report.master, None, None);
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        section_title(ui, "Suggested changes");
        if !report.suggestions.is_empty() {
            let eligible = report
                .suggestions
                .iter()
                .filter(|suggestion| !suggestion.protected(&state.project))
                .map(|suggestion| suggestion.id);
            if ui.small_button("Select all").clicked() {
                state.mix_selected_ids.extend(eligible);
            }
            if ui.small_button("Clear selection").clicked() {
                state.mix_selected_ids.clear();
            }
        }
    });
    if report.suggestions.is_empty() {
        caption(ui, "No adjustments were suggested for this range.");
    }
    for suggestion in &report.suggestions {
        ui.push_id(suggestion.id, |ui| {
            change_row(
                ui,
                &state.project,
                suggestion,
                Some(&mut state.mix_selected_ids),
            )
        });
    }
    ui.collapsing("Measurement details", |ui| {
        caption(
            ui,
            format!(
                "{} Hz · Stereo correlation {}",
                report.sample_rate,
                format_metric(report.master.correlation, |v| format!("{v:+.2}"))
            ),
        );
        for track in &report.tracks {
            ui.horizontal_wrapped(|ui| {
                ui.label(theme::text_semibold(&track.name, 11.5, TEXT_PRIMARY));
                caption(
                    ui,
                    format!(
                        "Peak {} · Active RMS {} · {}",
                        format_metric(track.metrics.peak_db, |v| format!("{v:.1} dBFS")),
                        format_metric(track.metrics.active_rms_db, |v| format!("{v:.1} dBFS")),
                        format_metric(track.metrics.loudness_lufs, |v| format!("{v:.1} LUFS"))
                    ),
                );
            });
        }
        for pair in &report.masking {
            let left = state
                .project
                .find_track(pair.left)
                .map_or("Track", |track| track.name.as_str());
            let right = state
                .project
                .find_track(pair.right)
                .map_or("Track", |track| track.name.as_str());
            let band = BAND_LABELS
                .get(pair.band)
                .copied()
                .unwrap_or("Frequency band");
            caption(
                ui,
                format!(
                    "{left} and {right} · {band} · {:.0}% overlap",
                    pair.overlap * 100.0
                ),
            );
        }
        for note in &report.notes {
            caption(ui, note);
        }
    });
}

fn change_row(
    ui: &mut Ui,
    project: &Project,
    suggestion: &MixSuggestion,
    selected: Option<&mut BTreeSet<usize>>,
) {
    let track = suggestion.track.and_then(|id| project.find_track(id));
    let protected = suggestion.protected(project);
    let (control, icon, tint) = match suggestion.change {
        MixChange::Gain { .. } => ("Gain", icons::FADERS, ACCENT_BLUE),
        MixChange::Pan { .. } => ("Pan", icons::ARROWS_LEFT_RIGHT, theme::ACCENT_PURPLE),
        MixChange::Eq { .. } => ("EQ", icons::EQUALIZER, ACCENT_BLUE),
        MixChange::Compression { .. } => ("Dynamics", icons::WAVEFORM, ACCENT_AMBER),
    };
    theme::inner_card_frame()
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                let channel = track.map_or("Master", |track| &track.name);
                let title = theme::text_semibold(channel, 12.5, TEXT_PRIMARY);
                if let Some(selected) = selected {
                    let mut checked = !protected && selected.contains(&suggestion.id);
                    if ui
                        .add_enabled(!protected, egui::Checkbox::new(&mut checked, title))
                        .changed()
                    {
                        if checked {
                            selected.insert(suggestion.id);
                        } else {
                            selected.remove(&suggestion.id);
                        }
                    }
                } else {
                    ui.label(title);
                }
                if protected {
                    ui.label(theme::text_semibold("Protected", 10.5, ACCENT_AMBER))
                        .on_hover_text(
                            "A channel lock or active automation protects this control.",
                        );
                }
                egui::Frame::new()
                    .fill(tint.gamma_multiply(0.10))
                    .corner_radius(5)
                    .inner_margin(Margin::symmetric(6, 2))
                    .show(ui, |ui| {
                        ui.label(theme::text_semibold(
                            format!("{icon}  {control}"),
                            10.5,
                            tint,
                        ));
                    });
                let value = match suggestion.change {
                    MixChange::Gain { delta_db } => track.map_or_else(
                        || format!("Output trim  {delta_db:+.1} dB after effects"),
                        |track| {
                            format!(
                                "{}  →  {}",
                                super::mixing::gain_label(track.gain),
                                super::mixing::gain_label(
                                    track.gain * 10_f32.powf(delta_db / 20.0)
                                )
                            )
                        },
                    ),
                    MixChange::Pan { pan } => {
                        let before = track.map_or(0.0, |track| track.pan);
                        draw_pan_delta(ui, before, pan);
                        format!(
                            "{}  →  {}",
                            AutomationTarget::Pan.format_value(before),
                            AutomationTarget::Pan.format_value(pan)
                        )
                    }
                    MixChange::Eq {
                        frequency_hz,
                        gain_db,
                        ..
                    } => format!("{gain_db:+.1} dB at {frequency_hz:.0} Hz"),
                    MixChange::Compression {
                        threshold_db,
                        ratio,
                        ..
                    } => format!("{ratio:.1}:1 at {threshold_db:.1} dB"),
                };
                ui.label(theme::text_mono(value, 11.5, TEXT_PRIMARY));
            });
            ui.collapsing(
                theme::text_regular(&suggestion.title, 11.5, TEXT_MUTED),
                |ui| {
                    caption(ui, &suggestion.reason);
                },
            );
        });
}

fn draw_pan_delta(ui: &mut Ui, before: f32, after: f32) {
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width().min(82.0), 16.0),
        Sense::hover(),
    );
    let middle = rect.center();
    let range = (rect.width() * 0.5 - 4.0).max(0.0);
    let origin = Pos2::new(middle.x + before.clamp(-1.0, 1.0) * range, middle.y);
    let destination = Pos2::new(middle.x + after.clamp(-1.0, 1.0) * range, middle.y);
    let painter = ui.painter();
    painter.line_segment(
        [rect.left_center(), rect.right_center()],
        Stroke::new(2.0_f32, BORDER_SUBTLE),
    );
    painter.line_segment(
        [middle - Vec2::new(0.0, 4.0), middle + Vec2::new(0.0, 4.0)],
        Stroke::new(1.0_f32, theme::BORDER_STRONG),
    );
    painter.line_segment(
        [origin, destination],
        Stroke::new(2.0_f32, theme::ACCENT_BLUE_BORDER),
    );
    painter.circle_stroke(origin, 3.5, Stroke::new(1.0_f32, TEXT_MUTED));
    painter.circle_filled(destination, 4.0, ACCENT_BLUE);
}

fn selected_auto(state: &DawUi) -> Option<&AutoMixCandidate> {
    state
        .auto_mix_preview_state
        .as_ref()?
        .candidates
        .get(state.auto_mix_selected_candidate)
}

fn auto_choice(
    ui: &mut Ui,
    candidate: &AutoMixCandidate,
    width: f32,
    selected: bool,
) -> egui::Response {
    let (icon, detail, tint) = match candidate.style {
        AutoMixStyle::Natural => (icons::EQUALIZER, "Tonal balance", theme::ACCENT_GREEN),
        AutoMixStyle::Punchy => (icons::LIGHTNING, "Transient control", ACCENT_AMBER),
        AutoMixStyle::Wide => (icons::ARROWS_LEFT_RIGHT, "Stereo placement", ACCENT_BLUE),
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 77.0), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            response.enabled(),
            selected,
            candidate.style.label(),
        )
    });
    let painter = ui.painter_at(rect);
    let active = response.hovered() || response.has_focus();
    let fill = if selected {
        ACCENT_BLUE_SOFT
    } else if active {
        SURFACE_SUBTLE
    } else {
        SURFACE_WHITE
    };
    let border = if selected || active {
        theme::ACCENT_BLUE_BORDER
    } else {
        BORDER_SUBTLE
    };
    painter.rect_filled(rect, 9, fill);
    painter.rect_stroke(rect, 9, Stroke::new(1.0_f32, border), StrokeKind::Inside);
    let inner = rect.shrink2(Vec2::new(11.0, 8.0));
    let glyph = Rect::from_min_size(inner.min, Vec2::splat(23.0));
    painter.rect_filled(glyph, 6, tint.gamma_multiply(0.12));
    painter.text(
        glyph.center(),
        Align2::CENTER_CENTER,
        icon,
        theme::font_regular(15.0),
        tint,
    );
    painter.text(
        Pos2::new(glyph.right() + 6.0, glyph.center().y),
        Align2::LEFT_CENTER,
        candidate.style.label(),
        theme::font_bold(13.0),
        TEXT_PRIMARY,
    );
    let score = candidate.score.total.clamp(0.0, 100.0);
    painter.text(
        Pos2::new(inner.right(), inner.top() + 39.0),
        Align2::RIGHT_CENTER,
        format!("{score:.0}/100"),
        theme::font_mono(10.5),
        tint,
    );
    painter.text(
        Pos2::new(inner.left(), inner.top() + 39.0),
        Align2::LEFT_CENTER,
        detail,
        theme::font_regular(10.5),
        TEXT_SECONDARY,
    );
    let rail = Rect::from_min_size(
        Pos2::new(inner.left(), inner.bottom() - 3.0),
        Vec2::new(inner.width(), 3.0),
    );
    painter.rect_filled(rail, 2, BORDER_SUBTLE);
    painter.rect_filled(
        Rect::from_min_size(
            rail.min,
            Vec2::new(rail.width() * score / 100.0, rail.height()),
        ),
        2,
        tint,
    );
    response.on_hover_text(format!(
        "{} · {detail} · {} changes",
        candidate.style.label(),
        candidate.changes.len()
    ))
}

fn auto_review(ui: &mut Ui, state: &mut DawUi) {
    let Some(preview) = &state.auto_mix_preview_state else {
        empty_review(
            ui,
            "Compare three mixes",
            "Generate Natural, Punchy and Wide mixes from the selected range.",
        );
        return;
    };
    section_title(ui, "Mix alternatives");
    let width = ui.available_width();
    let gap = ui.spacing().item_spacing.x;
    let columns = ((width + gap) / (164.0 + gap)).floor().clamp(1.0, 3.0);
    let card_width = ((width - gap * (columns - 1.0)) / columns).floor();
    ui.horizontal_wrapped(|ui| {
        for (index, candidate) in preview.candidates.iter().enumerate() {
            let selected = index == state.auto_mix_selected_candidate;
            if ui
                .add_enabled_ui(!state.auto_mix_pending_flag, |ui| {
                    auto_choice(ui, candidate, card_width, selected)
                })
                .inner
                .clicked()
            {
                state.auto_mix_selected_candidate = index;
            }
        }
    });
    let Some(candidate) = preview.candidates.get(state.auto_mix_selected_candidate) else {
        return;
    };
    metrics(
        ui,
        &format!("Measured {} mix", candidate.style.label()),
        &candidate.report.master,
        None,
        Some((&preview.baseline.master, None)),
    );
    ui.add_space(5.0);
    ui.horizontal_wrapped(|ui| {
        section_title(ui, "Mixer changes");
        caption(ui, format!("{} proposed", candidate.changes.len()));
    });
    if candidate.changes.is_empty() {
        caption(ui, "This alternative has no applicable mixer changes.");
    }
    ui.push_id(candidate.style.label(), |ui| {
        for suggestion in &candidate.changes {
            ui.push_id(suggestion.id, |ui| {
                change_row(ui, &state.project, suggestion, None)
            });
        }
    });
    ui.collapsing("Score and analysis details", |ui| {
        caption(
            ui,
            format!(
                "Headroom {:.0} · Masking {:.0} · Dynamics {:.0} · Phase {:.0} · Intent {:.0}",
                candidate.score.headroom,
                candidate.score.masking,
                candidate.score.dynamics,
                candidate.score.phase,
                candidate.score.intent
            ),
        );
        for section in &candidate.sections {
            caption(
                ui,
                format!("{} · {:.0}/100", section.name, section.score.total),
            );
        }
        for reason in &candidate.reasons {
            caption(ui, reason);
        }
    });
}

fn selected_master(state: &DawUi) -> Option<&MasterCandidate> {
    state
        .master_preview_state
        .as_ref()?
        .candidates
        .get(state.master_selected_candidate)
}

fn master_selection(state: &DawUi) -> Vec<usize> {
    selected_master(state)
        .into_iter()
        .flat_map(|candidate| candidate.changes.iter().enumerate())
        .filter(|(index, suggestion)| {
            state.master_selected_changes.contains(index)
                && !suggestion.change.locked(&state.project)
        })
        .map(|(index, _)| index)
        .collect()
}

fn master_review(ui: &mut Ui, state: &mut DawUi) {
    let Some(preview) = &state.master_preview_state else {
        empty_review(
            ui,
            "Master review",
            "Analyze one loudness target or generate all four with Auto Master.",
        );
        return;
    };
    section_title(ui, "Mastering proposals");
    ui.horizontal_wrapped(|ui| {
        for (index, candidate) in preview.candidates.iter().enumerate() {
            let text = format!(
                "{}  {:.0} LUFS",
                candidate.target.label(),
                candidate.target.target_lufs()
            );
            if button(
                ui,
                &text,
                index == state.master_selected_candidate,
                !state.master_pending_flag,
            )
            .clicked()
            {
                state.master_selected_candidate = index;
                state.master_selected_changes = (0..candidate.changes.len()).collect();
            }
        }
    });
    let Some(candidate) = preview.candidates.get(state.master_selected_candidate) else {
        return;
    };
    metrics(
        ui,
        "Projected master",
        &candidate.report.metrics,
        candidate.report.estimated_true_peak_db,
        Some((
            &preview.baseline.metrics,
            preview.baseline.estimated_true_peak_db,
        )),
    );
    ui.add_space(5.0);
    ui.horizontal_wrapped(|ui| {
        section_title(ui, "Master chain");
        caption(ui, format!("Score {:.0}/100", candidate.score));
        if !candidate.changes.is_empty() && ui.small_button("Select all").clicked() {
            state.master_selected_changes = (0..candidate.changes.len()).collect();
        }
    });
    if candidate.changes.is_empty() {
        caption(ui, "The selected target has no processing changes.");
    }
    for (index, suggestion) in candidate.changes.iter().enumerate() {
        ui.push_id((state.master_selected_candidate, index), |ui| {
            let protected = suggestion.change.locked(&state.project);
            theme::inner_card_frame()
                .inner_margin(Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    let mut checked = !protected && state.master_selected_changes.contains(&index);
                    if ui
                        .add_enabled(
                            !protected,
                            egui::Checkbox::new(&mut checked, &suggestion.title),
                        )
                        .changed()
                    {
                        if checked {
                            state.master_selected_changes.insert(index);
                        } else {
                            state.master_selected_changes.remove(&index);
                        }
                    }
                    ui.collapsing("Processing details", |ui| caption(ui, &suggestion.reason));
                    if protected {
                        ui.label(theme::text_semibold("Protected", 10.5, ACCENT_AMBER));
                    }
                });
        });
    }
    ui.collapsing("Measurement details", |ui| {
        for reason in &candidate.reasons {
            caption(ui, reason);
        }
        for note in &candidate.report.notes {
            caption(ui, note);
        }
    });
}

fn footer(ui: &mut Ui, state: &DawUi, audio: &AudioView, actions: &mut Vec<UiAction>) {
    let page = state.assistant_modal;
    let (pending, cancel, status) = match page {
        AssistantModal::Mix => (
            state.mix_pending_flag,
            UiAction::CancelMix,
            &state.mix_message_text,
        ),
        AssistantModal::AutoMix => (
            state.auto_mix_pending_flag,
            UiAction::CancelAutoMix,
            &state.auto_mix_message_text,
        ),
        AssistantModal::Master => (
            state.master_pending_flag,
            UiAction::CancelMaster,
            &state.master_message_text,
        ),
        AssistantModal::None => return,
    };
    let ready = !state.mix_pending_flag
        && !state.auto_mix_pending_flag
        && !state.master_pending_flag
        && !state.reference_pending_flag
        && !audio.recording
        && audio.count_in_beats_remaining <= 0.0;
    let selected = match page {
        AssistantModal::Mix => state.mix_selected(),
        AssistantModal::Master => master_selection(state),
        _ => Vec::new(),
    };
    let has_result = match page {
        AssistantModal::Mix => state.mix_report_state.is_some(),
        AssistantModal::AutoMix => selected_auto(state).is_some(),
        AssistantModal::Master => selected_master(state).is_some(),
        AssistantModal::None => false,
    };
    let may_apply = ready
        && if page == AssistantModal::AutoMix {
            selected_auto(state).is_some_and(|candidate| {
                !candidate.changes.is_empty()
                    && candidate
                        .changes
                        .iter()
                        .all(|suggestion| !suggestion.protected(&state.project))
            })
        } else {
            !selected.is_empty()
        };

    ui.horizontal_wrapped(|ui| {
        if pending {
            ui.spinner();
            if button(ui, "Cancel", false, true).clicked() {
                actions.push(cancel);
            }
        } else {
            match page {
                AssistantModal::Mix => {
                    let settings = &state.project.mix_settings;
                    let valid =
                        time_window(&state.project, settings.start_beat, settings.length_beats)
                            .is_ok()
                            && settings.validate().is_ok();
                    if button(ui, "Analyze Mix", !has_result, ready && valid).clicked() {
                        actions.push(UiAction::AnalyzeMix);
                    }
                }
                AssistantModal::AutoMix => {
                    let (start, length) = auto_range(&state.project);
                    if button(
                        ui,
                        "Generate Auto Mix",
                        !has_result,
                        ready && time_window(&state.project, start, length).is_ok(),
                    )
                    .clicked()
                    {
                        actions.push(UiAction::GenerateAutoMix);
                    }
                }
                AssistantModal::Master => {
                    let settings = &state.project.master_settings;
                    let valid = ready
                        && time_window(&state.project, settings.start_beat, settings.length_beats)
                            .is_ok()
                        && settings.validate().is_ok();
                    if button(ui, "Analyze Master", !has_result, valid).clicked() {
                        actions.push(UiAction::AnalyzeMaster);
                    }
                    if button(ui, "Auto Master", false, valid).clicked() {
                        actions.push(UiAction::GenerateAutoMaster);
                    }
                }
                AssistantModal::None => {}
            }
        }
        if has_result {
            let can_preview = ready && audio.active_engine;
            let hint = if audio.active_engine {
                "Play the measured range"
            } else {
                "Enable audio output in Audio Settings to hear the preview."
            };
            let audition = match page {
                AssistantModal::Mix if state.mix_previewing => Some(state.mix_preview_processed),
                AssistantModal::AutoMix if state.auto_mix_previewing_flag => state
                    .auto_mix_preview_candidate
                    .map_or(Some(false), |index| {
                        (index == state.auto_mix_selected_candidate).then_some(true)
                    }),
                AssistantModal::Master if state.master_previewing => {
                    Some(state.master_preview_processed)
                }
                _ => None,
            };
            if button(ui, "A · Original", audition == Some(false), can_preview)
                .on_disabled_hover_text(hint)
                .clicked()
            {
                actions.push(match page {
                    AssistantModal::Mix => UiAction::PreviewMix { processed: false },
                    AssistantModal::AutoMix => UiAction::PreviewAutoMix { candidate: None },
                    _ => UiAction::PreviewMaster {
                        candidate: None,
                        selected: vec![],
                    },
                });
            }
            if button(
                ui,
                "B · Preview",
                audition == Some(true),
                can_preview && may_apply,
            )
            .on_disabled_hover_text(hint)
            .clicked()
            {
                actions.push(match page {
                    AssistantModal::Mix => UiAction::PreviewMix { processed: true },
                    AssistantModal::AutoMix => UiAction::PreviewAutoMix {
                        candidate: Some(state.auto_mix_selected_candidate),
                    },
                    _ => UiAction::PreviewMaster {
                        candidate: Some(state.master_selected_candidate),
                        selected: selected.clone(),
                    },
                });
            }
            if (state.mix_previewing && page == AssistantModal::Mix
                || state.auto_mix_previewing_flag && page == AssistantModal::AutoMix
                || state.master_previewing && page == AssistantModal::Master)
                && button(ui, "Stop preview", false, true).clicked()
            {
                stop_preview(state, actions);
            }
            let label = if page == AssistantModal::Master {
                "Apply to Master"
            } else {
                "Apply to Mixer"
            };
            if page == AssistantModal::Master
                && selected_master(state).is_some_and(|candidate| {
                    candidate.changes.len() > selected.len()
                        && candidate
                            .changes
                            .iter()
                            .all(|suggestion| !suggestion.change.locked(&state.project))
                })
                && button(ui, "Apply all", false, ready).clicked()
            {
                actions.push(UiAction::ApplyAutoMaster {
                    candidate: state.master_selected_candidate,
                });
            }
            if button(ui, label, true, may_apply).clicked() {
                actions.push(match page {
                    AssistantModal::Mix => UiAction::ApplyMix { selected },
                    AssistantModal::AutoMix => UiAction::ApplyAutoMix {
                        candidate: state.auto_mix_selected_candidate,
                    },
                    _ => UiAction::ApplyMaster {
                        candidate: state.master_selected_candidate,
                        selected,
                    },
                });
            }
        }
        if page == AssistantModal::Master {
            if state.master_applied_flag && button(ui, "Reset Master", false, ready).clicked() {
                actions.push(UiAction::ResetMaster);
            }
        } else if state.mix_applied_flag && button(ui, "Reset Mix", false, ready).clicked() {
            actions.push(UiAction::ResetMix);
        }
    });
    if !status.is_empty() {
        ui.add_space(3.0);
        ui.add(egui::Label::new(theme::text_regular(status, 11.5, TEXT_SECONDARY)).truncate())
            .on_hover_text(status);
    }
}

fn show_reference_track_panel(
    ui: &mut Ui,
    state: &mut DawUi,
    actions: &mut Vec<UiAction>,
    for_master: bool,
) {
    let audio_clips = state
        .project
        .tracks
        .iter()
        .flat_map(|track| {
            track.clips.iter().filter_map(move |clip| {
                matches!(clip.content, ClipContent::Audio { .. })
                    .then(|| (clip.id, format!("{} · {}", track.name, clip.name)))
            })
        })
        .collect::<Vec<(Uuid, String)>>();
    let (reference, strength) = if for_master {
        let settings = &state.project.master_settings;
        (settings.reference.clone(), settings.match_strength)
    } else {
        let settings = &state.project.auto_mix_settings;
        (settings.reference.clone(), settings.match_strength)
    };
    let busy = state.reference_pending_flag;
    ui.horizontal_wrapped(|ui| {
        if button(ui, "Load audio file", false, !busy).clicked() {
            actions.push(UiAction::LoadReferenceTrack { for_master });
        }
        if reference.is_some() && ui.add_enabled(!busy, egui::Button::new("Clear")).clicked() {
            actions.push(UiAction::ClearReferenceTrack { for_master });
        }
        if busy {
            ui.spinner();
        }
    });
    if !audio_clips.is_empty() {
        ui.add_enabled_ui(!busy, |ui| {
            egui::ComboBox::from_id_salt(("reference_clip", for_master))
                .width(ui.available_width())
                .truncate()
                .selected_text("Use a project clip")
                .show_ui(ui, |ui| {
                    for (clip, label) in audio_clips {
                        if ui.selectable_label(false, label).clicked() {
                            actions.push(UiAction::AnalyzeClipAsReference { clip, for_master });
                        }
                    }
                });
        });
    }
    if !state.reference_message_text.is_empty() {
        caption(ui, &state.reference_message_text);
    }
    let Some(reference) = reference else {
        caption(ui, "Add a reference to compare loudness and tonal balance.");
        return;
    };
    ui.add_space(4.0);
    ui.label(theme::text_semibold(&reference.name, 12.0, TEXT_PRIMARY));
    caption(
        ui,
        format!(
            "{} · {} · {:.1} s",
            format_metric(reference.metrics.loudness_lufs, |v| format!("{v:.1} LUFS")),
            format_metric(reference.estimated_true_peak_db, |v| format!("{v:.1} dBTP")),
            reference.duration_seconds,
        ),
    );
    caption(ui, "Match strength");
    let mut percent = (strength * 100.0).round();
    let slider = ui.add(
        egui::Slider::new(&mut percent, 0.0..=100.0)
            .suffix("%")
            .max_decimals(0),
    );
    if slider.drag_started() || (slider.changed() && !slider.dragged()) {
        state.checkpoint();
    }
    if slider.changed() {
        if for_master {
            state.project.master_settings.match_strength = percent / 100.0;
            state.master_preview_state = None;
            state.master_selected_changes.clear();
            state.master_message_text.clear();
        } else {
            state.project.auto_mix_settings.match_strength = percent / 100.0;
            state.auto_mix_preview_state = None;
            state.auto_mix_message_text.clear();
        }
        write_settings(state, actions);
    }

    use crate::reference_audition::ReferenceSide;
    let comparison = state
        .reference_comparison
        .filter(|comparison| comparison.for_master == for_master);
    let playing = comparison.and_then(|comparison| comparison.playing);
    let label = match playing {
        Some((ReferenceSide::Mix, _)) => "Switch to reference",
        Some((ReferenceSide::Reference, _)) => "Switch to mix",
        None => "Compare at matched level",
    };
    let preparing = comparison.is_some() && playing.is_none();
    ui.horizontal_wrapped(|ui| {
        if button(
            ui,
            label,
            false,
            !preparing && !busy && reference.source_path.is_some(),
        )
        .clicked()
        {
            actions.push(UiAction::CompareReference { for_master });
        }
        if comparison.is_some() && ui.small_button("Stop").clicked() {
            actions.push(UiAction::StopReferenceComparison);
        }
    });
    if preparing {
        caption(ui, "Preparing level-matched playback…");
    }
    if let Some((side, lufs)) = playing {
        let name = if side == ReferenceSide::Mix {
            "Mix"
        } else {
            "Reference"
        };
        caption(ui, format!("Now playing {name} · {lufs:.1} LUFS"));
    }
    let baseline = if for_master {
        state
            .master_preview()
            .map(|preview| &preview.baseline.metrics)
    } else {
        state
            .auto_mix_preview()
            .map(|preview| &preview.baseline.master)
            .or_else(|| state.mix_report().map(|report| &report.master))
    };
    ui.horizontal_wrapped(|ui| {
        ui.label(theme::text_semibold(
            "Reference spectrum",
            11.0,
            ACCENT_BLUE,
        ));
        if baseline.is_some() {
            ui.label(theme::text_semibold("Mix", 11.0, ACCENT_AMBER));
        }
    });
    let max_energy = reference
        .metrics
        .bands
        .iter()
        .chain(baseline.into_iter().flat_map(|metrics| &metrics.bands))
        .copied()
        .fold(0.25_f32, f32::max);
    let (plot, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 50.0), Sense::hover());
    let plot = plot.shrink2(Vec2::new(3.0, 3.0));
    let width = plot.width() / BAND_LABELS.len() as f32;
    for (index, label) in BAND_LABELS.iter().enumerate() {
        let left = plot.left() + width * index as f32;
        let band =
            Rect::from_min_size(Pos2::new(left, plot.top()), Vec2::new(width, plot.height()));
        let reference_level = reference.metrics.bands[index] / max_energy;
        let column = |x: f32, proportion: f32, color| {
            let height = (proportion * plot.height()).clamp(1.0, plot.height());
            let bar = Rect::from_min_size(
                Pos2::new(x, plot.bottom() - height),
                Vec2::new(width * 0.26, height),
            );
            ui.painter().rect_filled(bar, CornerRadius::same(2), color);
        };
        column(left + width * 0.18, reference_level, ACCENT_BLUE);
        if let Some(baseline) = baseline {
            column(
                left + width * 0.52,
                baseline.bands[index] / max_energy,
                ACCENT_AMBER,
            );
        }
        ui.interact(
            band,
            ui.id().with(("reference_band", index)),
            Sense::hover(),
        )
        .on_hover_text(*label);
    }
}
