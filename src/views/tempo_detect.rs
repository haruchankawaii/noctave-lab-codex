use crate::tempo::{MAX_BPM, MIN_BPM};
use crate::tempo_detection::{TempoAnalysis, TempoGrid};
use crate::ui::{AudioView, DawUi, TempoDetectPhase, UiAction};
use crate::{theme, widgets};
use eframe::egui::{self, Margin, Pos2, Sense, Stroke, Vec2};

pub(super) fn show(
    ui_state: &mut DawUi,
    ctx: &egui::Context,
    audio: &AudioView,
    actions: &mut Vec<UiAction>,
) {
    let Some(draft) = ui_state.tempo_detect_dialog.as_mut() else {
        return;
    };
    let project = &ui_state.project;
    let clip = project.find_clip(draft.source.clip);
    if draft.tempo_map != project.tempo_map {
        draft.tempo_map.clone_from(&project.tempo_map);
        draft.grid.set_project_tempo = project.tempo_map.is_empty();
    }
    let mut open = true;
    let mut close = false;
    egui::Window::new("Detect Tempo & Downbeat")
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .default_width(516.0)
        .frame(theme::main_card_frame().inner_margin(Margin::same(16)))
        .show(ctx, |ui| {
            let Some(clip) = clip else {
                ui.label("The source clip was removed.");
                return;
            };
            ui.label(theme::text_bold(&clip.name, 13.0, theme::TEXT_PRIMARY));
            if draft.phase == TempoDetectPhase::Analyzing {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Listening for the beat…");
                    if theme::outline_button(ui, "Cancel", 24.0).clicked() {
                        close = true;
                    }
                });
                return;
            }
            let stale = !draft.source.matches(project);
            if stale || draft.analysis.is_none() {
                ui.label(if stale {
                    "The visible audio or meter changed."
                } else {
                    &draft.message
                });
                if theme::outline_button(ui, "Analyze Again", 24.0).clicked() {
                    actions.push(UiAction::DetectTempo { clip: clip.id });
                }
                return;
            }
            let analysis = draft.analysis.as_ref().unwrap();
            let previous = draft.grid;
            let preparing = draft.phase == TempoDetectPhase::PreparingPreview;
            let editing = !preparing && !audio.recording;
            if analysis.weak_pulse {
                ui.label(theme::text_regular(
                    "The pulse is unclear. Audition a tempo or use the length of an exact loop.",
                    11.5,
                    theme::TEXT_SECONDARY,
                ));
            }
            ui.add_enabled_ui(editing, |ui| {
                if !analysis.candidates.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Detected BPM");
                        for candidate in &analysis.candidates {
                            if theme::active_pill_button(
                                ui,
                                &format!("{:.1}", candidate.bpm),
                                (candidate.bpm - draft.grid.bpm).abs() < 0.05,
                                24.0,
                            )
                            .clicked()
                            {
                                draft.grid.bpm = candidate.bpm;
                                draft.grid.downbeat_seconds = candidate.downbeat_seconds;
                            }
                        }
                    });
                }
                if analysis.weak_pulse {
                    ui.horizontal_wrapped(|ui| {
                        ui.label("If this clip is an exact loop");
                        for bars in [1, 2, 4] {
                            let bpm = 60.0 * f64::from(bars) * project.beats_per_bar()
                                / draft.source.duration_seconds;
                            let title = format!(
                                "{bars} {} · {bpm:.1} BPM",
                                if bars == 1 { "bar" } else { "bars" }
                            );
                            if (MIN_BPM..=MAX_BPM).contains(&bpm)
                                && theme::outline_button(ui, &title, 22.0).clicked()
                            {
                                draft.grid.bpm = (bpm * 100.0).round() / 100.0;
                                draft.grid.downbeat_seconds = 0.0;
                            }
                        }
                    });
                }
                ui.horizontal_wrapped(|ui| {
                    ui.label("Tempo");
                    ui.add(
                        egui::DragValue::new(&mut draft.grid.bpm)
                            .range(MIN_BPM..=MAX_BPM)
                            .speed(0.2)
                            .max_decimals(2)
                            .suffix(" BPM"),
                    );
                    for (label, ratio) in [("Half-time", 0.5), ("Double-time", 2.0)] {
                        let bpm = draft.grid.bpm * ratio;
                        if ui
                            .add_enabled(
                                (MIN_BPM..=MAX_BPM).contains(&bpm),
                                egui::Button::new(label),
                            )
                            .clicked()
                        {
                            draft.grid.bpm = bpm;
                        }
                    }
                });
                let max_downbeat =
                    (analysis.seconds.min(draft.source.duration_seconds) - 0.000_01).max(0.0);
                draw_waveform(
                    ui,
                    analysis,
                    &mut draft.grid,
                    project.time_signature,
                    max_downbeat,
                );
                ui.horizontal_wrapped(|ui| {
                    ui.label("First downbeat");
                    ui.add(
                        egui::DragValue::new(&mut draft.grid.downbeat_seconds)
                            .range(0.0..=max_downbeat)
                            .speed(0.001)
                            .fixed_decimals(3)
                            .suffix(" s"),
                    )
                    .on_hover_text("Set the time from the start of this clip.");
                    if theme::outline_button(ui, "Use Clip Start", 22.0).clicked() {
                        draft.grid.downbeat_seconds = 0.0;
                    }
                });
                if analysis.seconds + 0.01 < draft.source.duration_seconds {
                    ui.label(theme::text_regular(
                        format!("Showing the first {:.0} s of the clip.", analysis.seconds),
                        11.0,
                        theme::TEXT_MUTED,
                    ));
                }
                ui.separator();
                let tempo_label = if project.tempo_map.is_empty() {
                    "Set project BPM"
                } else {
                    "Replace tempo automation with this BPM"
                };
                ui.checkbox(&mut draft.grid.set_project_tempo, tempo_label)
                    .on_hover_text("This is part of the same Undo step as aligning the clip.");
                let automatic = TempoGrid {
                    bar: None,
                    ..draft.grid
                };
                let mut bar = draft.grid.bar.unwrap_or_else(|| {
                    draft
                        .source
                        .placement(project, automatic)
                        .map_or(1, |(bar, _)| bar)
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label("Align downbeat to");
                    if ui
                        .add(
                            egui::DragValue::new(&mut bar)
                                .range(1..=u32::MAX)
                                .prefix("Bar "),
                        )
                        .changed()
                    {
                        draft.grid.bar = Some(bar);
                    }
                    if draft.grid.bar.is_some() && theme::outline_button(ui, "Auto", 22.0).clicked()
                    {
                        draft.grid.bar = None;
                    }
                });
            });

            if previous != draft.grid {
                draft.message.clear();
                if draft.phase == TempoDetectPhase::Previewing {
                    actions.push(UiAction::StopTempoPreview);
                }
            }
            let placement = draft.source.placement(project, draft.grid);
            if let Err(error) = &placement {
                ui.label(theme::text_regular(error, 11.5, theme::ACCENT_AMBER));
            } else if clip.locked {
                ui.label(theme::text_regular(
                    "Unlock the clip to apply the alignment.",
                    11.5,
                    theme::TEXT_SECONDARY,
                ));
            }
            ui.horizontal_wrapped(|ui| {
                if preparing || draft.phase == TempoDetectPhase::Previewing {
                    if preparing {
                        ui.spinner();
                    }
                    if theme::outline_button(ui, "Stop Preview", 26.0).clicked() {
                        actions.push(UiAction::StopTempoPreview);
                    }
                } else if ui
                    .add_enabled_ui(!audio.recording, |ui| {
                        theme::outline_button(ui, "Preview with Click", 26.0)
                    })
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::PreviewDetectedTempo);
                }
                if ui
                    .add_enabled_ui(editing && !clip.locked && placement.is_ok(), |ui| {
                        theme::primary_button(ui, "Apply", 26.0)
                    })
                    .inner
                    .clicked()
                {
                    actions.push(UiAction::ApplyDetectedTempo);
                }
            });
            if !draft.message.is_empty() {
                ui.label(theme::text_regular(&draft.message, 11.5, theme::TEXT_MUTED));
            }
        });
    if close || !open {
        actions.push(UiAction::CloseTempoDetector);
    }
}

fn draw_waveform(
    ui: &mut egui::Ui,
    analysis: &TempoAnalysis,
    grid: &mut TempoGrid,
    meter: [u8; 2],
    max_downbeat: f64,
) {
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), 68.0),
        Sense::click_and_drag(),
    );
    if (response.clicked() || response.dragged())
        && let Some(point) = response.interact_pointer_pos()
    {
        let fraction = f64::from((point.x - rect.left()) / rect.width().max(1.0));
        grid.downbeat_seconds = (fraction * analysis.seconds).clamp(0.0, max_downbeat);
    }
    response.on_hover_text("Click or drag to place the first downbeat.");
    let painter = ui.painter();
    painter.rect_filled(rect, 7.0, theme::SURFACE_MUTED);
    let x_for = |seconds: f64| rect.left() + (seconds / analysis.seconds) as f32 * rect.width();
    let beat_seconds = 60.0 / grid.bpm * 4.0 / f64::from(meter[1].max(1));
    let pulses = f64::from(meter[0].max(1));
    let meters_only = x_for(beat_seconds) - rect.left() < 14.0;
    let step = if meters_only {
        beat_seconds * pulses
    } else {
        beat_seconds
    };
    if x_for(step) - rect.left() >= 6.0 {
        let first = (-grid.downbeat_seconds / step).ceil() as i64;
        let last = ((analysis.seconds - grid.downbeat_seconds) / step).floor() as i64;
        for index in first..=last {
            let x = x_for(grid.downbeat_seconds + index as f64 * step);
            let major = meters_only || index.rem_euclid(pulses as i64) == 0;
            let color = if major {
                theme::ACCENT_BLUE_BORDER
            } else {
                theme::BORDER_STRONG
            };
            painter.line_segment(
                [Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())],
                Stroke::new(1.0_f32, color),
            );
        }
    }
    widgets::draw_waveform_peaks_preview(painter, rect, &analysis.peaks, theme::TEXT_SECONDARY);
    let x = x_for(grid.downbeat_seconds);
    painter.line_segment(
        [Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())],
        Stroke::new(2.0_f32, theme::ACCENT_BLUE),
    );
}
