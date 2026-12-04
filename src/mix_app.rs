//! Offline mix inspection and editorially separate A/B playback.
use super::*;

const ANALYSIS_RATE: u32 = 48_000;

pub(super) fn has_mix_plugins(project: &Project) -> bool {
    use noctave_lab::effects::EffectKind::Vst3;
    project.tracks.iter().any(|track| track.plugin.is_some())
        || project.tracks.iter().flat_map(|track| &track.effects)
            .chain(project.routing.buses.iter().flat_map(|bus| &bus.effects))
            .chain(&project.master_effects)
            .any(|effect| effect.kind() == Vst3)
}

/// Reset owns only mixer deltas; it never restores an old arrangement snapshot.
pub(super) struct AppliedMix {
    before: Project,
    after: Project,
}

impl AppliedMix {
    pub(super) fn new(before: Project, after: Project) -> Self {
        Self { before, after }
    }
    pub(super) fn restored(&self, project: &Project) -> bool {
        mixer_signature(project) == mixer_signature(&self.before)
    }
}

pub(super) fn mixer_signature(project: &Project) -> String {
    serde_json::to_string(&(
        project.id,
        project.master_gain,
        &project.master_effects,
        &project.master_mix_locks,
        project
            .tracks
            .iter()
            .map(|track| {
                (
                    track.id,
                    track.gain,
                    track.pan,
                    &track.effects,
                    &track.mix_locks,
                )
            })
            .collect::<Vec<_>>(),
    ))
    .unwrap_or_default()
}

impl App {
    pub(super) fn mix_busy(&self) -> bool {
        self.composition_recording()
            || self.analysis_jobs.pending()
            || self.harmony_jobs.pending()
            || self.bass_jobs.pending()
            || self.auto_mix_jobs.pending()
            || self.master_jobs.pending()
            || self.rhythm_jobs.pending()
            || self.tempo_fit_jobs.pending()
            || self.export_running
            || !self.freezing.is_empty()
            || self.cache_runtime.locked()
            || self.audio_restart.is_some()
            || self.snapshot.is_some()
            || self.closing
    }

    pub(super) fn request_mix_analysis(&mut self) {
        if self.mix_busy() {
            self.ui.set_mix_message(
                "Finish recording or the active render before analyzing the mix".into(),
            );
            return;
        }
        self.stop_idea_preview(true);
        self.sync();
        if let Some(engine) = &self.engine && has_mix_plugins(&self.ui.project) {
            // Opaque instrument and effect edits belong in the measured graph.
            self.mix_jobs.cancel();
            self.snapshot = Some(SnapshotAction::Mix);
            self.ui.set_mix_pending(true);
            self.ui.set_mix_message("Reading the current plug-in settings…".into());
            for track in &self.ui.project.tracks {
                if track.plugin.is_some() {
                    engine.close_editor(track.id);
                    self.cache_runtime.open_editors.remove(&track.id);
                    self.pending_editors.remove(&track.id);
                }
            }
            engine.request_states();
        } else {
            self.analyze_mix();
        }
    }

    pub(super) fn snapshot_mix_action(&mut self, action: SnapshotAction) -> bool {
        let auto = matches!(
            &action,
            SnapshotAction::AutoMix
                | SnapshotAction::AutoMixPreview(_)
                | SnapshotAction::AutoMixApply(_)
        );
        if self.mix_busy() || self.mix_jobs.pending() {
            let message =
                "Finish recording or analysis before comparing or applying the mix".into();
            if auto {
                self.ui.set_auto_mix_message(message);
            } else {
                self.ui.set_mix_message(message);
            }
            return true;
        }
        if self.engine.is_none() || !has_mix_plugins(&self.ui.project) {
            return false;
        }
        self.stop_idea_preview(true);
        self.sync();
        if let Some(engine) = &self.engine {
            for track in &self.ui.project.tracks {
                if track.plugin.is_some() {
                    engine.close_editor(track.id);
                    self.cache_runtime.open_editors.remove(&track.id);
                    self.pending_editors.remove(&track.id);
                }
            }
            self.snapshot = Some(action);
            let message = "Reading the current plug-in settings…".into();
            if auto {
                self.ui.set_auto_mix_pending(true);
                self.ui.set_auto_mix_message(message);
            } else {
                self.ui.set_mix_pending(true);
                self.ui.set_mix_message(message);
            }
            engine.request_states();
        }
        true
    }

    pub(super) fn request_mix_preview(&mut self, processed: bool) {
        if !self.snapshot_mix_action(SnapshotAction::MixPreview(processed)) {
            self.preview_mix(processed);
        }
    }

    pub(super) fn request_mix_apply(&mut self, selected: Vec<usize>) {
        if !self.snapshot_mix_action(SnapshotAction::MixApply(selected.clone())) {
            self.apply_mix(&selected);
        }
    }

    pub(super) fn analyze_mix(&mut self) {
        if self.mix_busy() {
            self.ui.set_mix_pending(false);
            self.ui.set_mix_message(
                "Finish recording or the active render before analyzing the mix".into(),
            );
            return;
        }
        let settings = self.ui.project.mix_settings.clone();
        if let Err(error) = settings.validate() {
            self.ui.set_mix_result(Err(error));
            return;
        }
        self.stop_idea_preview(true);
        self.cache_activity();
        let project = self.ui.project.clone();
        let directory = self.directory.clone();
        let (request, cancelled) = self.mix_jobs.start();
        self.ui.set_mix_pending(true);
        self.ui.set_mix_message("Measuring the selected mix range…".into());
        let (tx, rx) = mpsc::channel();
        self.jobs.push(rx);
        std::thread::spawn(move || {
            let result = (|| {
                let signature =
                    mix_assistant::input_signature(&project, &settings, &directory, ANALYSIS_RATE);
                let mut analyzer =
                    mix_assistant::MixAnalyzer::new(&project, &settings, ANALYSIS_RATE)?;
                audio::analyze_mix_audio(
                    &project,
                    &directory,
                    [
                        settings.start_beat,
                        settings.start_beat + settings.length_beats,
                    ],
                    ANALYSIS_RATE,
                    &cancelled,
                    |track, offset, frames| analyzer.push(track, offset, frames),
                )?;
                if cancelled.load(Ordering::Relaxed) {
                    return Err("Mix analysis cancelled".into());
                }
                if signature
                    != mix_assistant::input_signature(
                        &project,
                        &settings,
                        &directory,
                        ANALYSIS_RATE,
                    )
                {
                    return Err("Audio assets changed during analysis. Analyze again.".into());
                }
                let mut report = analyzer.finish();
                if cancelled.load(Ordering::Relaxed) {
                    return Err("Mix analysis cancelled".into());
                }
                report.signature = signature;
                Ok(Box::new(report))
            })();
            let _ = tx.send(JobResult::Mix {
                request,
                project: project.id,
                result,
            });
        });
    }

    pub(super) fn cancel_mix(&mut self) {
        if matches!(
            self.snapshot,
            Some(SnapshotAction::Mix | SnapshotAction::MixPreview(_) | SnapshotAction::MixApply(_))
        ) {
            // Snapshot completions have no request tag. Keep the serialization
            // barrier until the cancelled snapshot's completion is received.
            self.snapshot = Some(SnapshotAction::CancelledMix);
        }
        self.mix_jobs.cancel();
        self.ui.set_mix_pending(false);
        self.ui.set_mix_message(
            "Analysis cancelled; current mix and previous report are preserved".into(),
        );
    }

    pub(super) fn finish_mix(
        &mut self,
        request: Uuid,
        project: Uuid,
        result: Result<Box<mix_assistant::MixReport>, String>,
    ) {
        if !self.mix_jobs.finish(request) {
            return;
        }
        if project != self.ui.project.id {
            self.ui.set_mix_pending(false);
            return;
        }
        match result {
            Ok(report) if self.mix_report_current(&report) => {
                self.ui.set_mix_result(Ok(*report));
                self.message = "Mix analysis ready. Review the measured evidence, choose suggestions and compare A/B before Apply.".into();
            }
            Ok(_) => self.ui.set_mix_result(Err(
                "Mix, scope, locks or audio assets changed during analysis. Analyze again.".into(),
            )),
            Err(error) => self.ui.set_mix_result(Err(error)),
        }
    }

    fn mix_report_current(&self, report: &mix_assistant::MixReport) -> bool {
        report.signature
            == mix_assistant::input_signature(
                &self.ui.project,
                &self.ui.project.mix_settings,
                &self.directory,
                report.sample_rate,
            )
    }

    fn reviewed_mix(&self, selected: &[usize]) -> Result<Project, String> {
        if self.mix_busy() || self.mix_jobs.pending() {
            return Err("Finish recording or analysis before comparing or applying the mix".into());
        }
        let report = self.ui.mix_report().ok_or("Analyze the mix first")?;
        if !self.mix_report_current(report) {
            return Err("This report is stale. Analyze again before applying suggestions.".into());
        }
        mix_assistant::apply_selected(&self.ui.project, report, selected)
    }

    pub(super) fn preview_mix(&mut self, processed: bool) {
        let selected = self.ui.mix_selected();
        if self.mix_busy() || self.mix_jobs.pending() {
            self.ui
                .set_mix_message("Finish recording or analysis before comparing the mix".into());
            return;
        }
        let Some(report) = self.ui.mix_report() else {
            return;
        };
        if !self.mix_report_current(report) {
            self.ui
                .set_mix_message("This report is stale. Analyze again before comparing.".into());
            return;
        }
        let proposed = if processed {
            match self.reviewed_mix(&selected) {
                Ok(project) => project,
                Err(error) => {
                    self.ui.set_mix_message(error);
                    return;
                }
            }
        } else {
            self.ui.project.clone()
        };
        let report = self.ui.mix_report().unwrap();
        let range = [
            report.settings.start_beat,
            report.settings.start_beat + report.settings.length_beats,
        ];
        let project = if processed {
            proposed
        } else {
            self.ui.project.clone()
        };
        let previous = self.idea_preview;
        let position = previous.map_or_else(|| self.position(), |preview| preview.position);
        let playing = previous.map_or_else(
            || {
                self.engine
                    .as_ref()
                    .is_some_and(|engine| engine.status().playing)
            },
            |preview| preview.playing,
        );
        self.stop_idea_preview(false);
        self.reset_live_notes();
        let Some(engine) = &self.engine else {
            self.ui.set_mix_message(
                "Open Audio settings to hear A/B. Measurements and Apply are available offline."
                    .into(),
            );
            return;
        };
        let request = Uuid::new_v4();
        match engine.preview(request, &project, &self.directory, range[0], range[1]) {
            Ok(()) => {
                self.idea_preview = Some(IdeaPreviewSession {
                    request,
                    source: self.ui.project.id,
                    mode: IdeaPreviewMode::Interpreted,
                    position,
                    playing,
                    harmony: false,
                    bass: false,
                    rhythm: false,
                    mix: true,
                    auto_mix: false,
                    master: false,
                });
                self.ui.set_mix_previewing(true);
                self.ui.set_mix_preview_mode(processed);
                self.sync_needed = false;
                self.ui.set_mix_message(
                    if processed {
                        "B · selected suggestions"
                    } else {
                        "A · current mix"
                    }
                    .into(),
                );
            }
            Err(error) => {
                engine.seek(position);
                if playing {
                    engine.play();
                }
                self.ui.set_mix_message(error);
            }
        }
    }

    pub(super) fn stop_mix_preview(&mut self) {
        if self.idea_preview.is_some_and(|preview| preview.mix) {
            self.stop_idea_preview(true);
        }
        self.ui.set_mix_previewing(false);
    }

    pub(super) fn apply_mix(&mut self, selected: &[usize]) {
        if selected.is_empty() {
            self.ui
                .set_mix_message("Choose at least one suggestion to apply".into());
            return;
        }
        let project = match self.reviewed_mix(selected) {
            Ok(project) => project,
            Err(error) => {
                self.ui.set_mix_message(error);
                return;
            }
        };
        self.commit_assisted_mix(project, "Mix Assistant changes applied to the mixer.");
    }

    pub(super) fn commit_assisted_mix(&mut self, project: Project, message: &str) {
        self.stop_idea_preview(true);
        self.ui.checkpoint();
        self.applied_mix = Some(AppliedMix::new(self.ui.project.clone(), project.clone()));
        self.ui.project = project;
        self.ui.project_changed();
        self.ui.clear_assistant_reports();
        self.ui.set_mix_applied(true);
        self.ui.workspace = noctave_lab::ui::WorkspaceTab::Mixing;
        self.ui.mix_filter = noctave_lab::ui::MixFilter::Semua;
        self.ui.assistant_modal = noctave_lab::ui::AssistantModal::None;
        self.sync_needed = true;
        self.message = format!("{message} Undo reverses the changes together.");
        self.set_mix_reset_message(message.into());
    }

    pub(super) fn reset_mix(&mut self) {
        if self.mix_busy() || self.mix_jobs.pending() {
            self.set_mix_reset_message(
                "Finish recording or analysis before resetting applied suggestions".into(),
            );
            return;
        }
        let Some(applied) = &self.applied_mix else {
            return;
        };
        // A later manual mixer change belongs to the user. Do not overwrite it.
        if mixer_signature(&self.ui.project) != mixer_signature(&applied.after) {
            self.set_mix_reset_message("Mixer controls or locks changed after Apply. Use Undo to review history; Reset will preserve those edits.".into());
            return;
        }
        let mut restored = self.ui.project.clone();
        for track in &mut restored.tracks {
            if let Some(before) = applied.before.find_track(track.id) {
                track.gain = before.gain;
                track.pan = before.pan;
                track.effects = before.effects.clone();
            }
        }
        restored.master_gain = applied.before.master_gain;
        restored.master_effects = applied.before.master_effects.clone();
        if let Err(error) = restored.validate() {
            self.set_mix_reset_message(error);
            return;
        }
        self.stop_idea_preview(true);
        self.ui.checkpoint();
        self.ui.project = restored;
        self.ui.project_changed();
        self.ui.clear_assistant_reports();
        self.applied_mix = None;
        self.ui.set_mix_applied(false);
        self.sync_needed = true;
        self.set_mix_reset_message(
            "Applied mixer changes reset as one Undo; current clips and notes are preserved."
                .into(),
        );
    }

    fn set_mix_reset_message(&mut self, message: String) {
        self.ui.set_mix_message(message.clone());
        self.ui.set_auto_mix_message(message);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn fixture(directory: &Path) -> App {
        let path = directory.join("mix-source.wav");
        let mut writer = hound::WavWriter::create(
            &path,
            hound::WavSpec {
                channels: 2,
                sample_rate: ANALYSIS_RATE,
                bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float,
            },
        )
        .unwrap();
        for i in 0..ANALYSIS_RATE {
            let sample =
                (i as f32 * 440.0 * std::f32::consts::TAU / ANALYSIS_RATE as f32).sin() * 0.8;
            writer.write_sample(sample).unwrap();
            writer.write_sample(sample).unwrap();
        }
        writer.finalize().unwrap();
        let mut app = crate::tests::offline_app(directory);
        app.ui.project.mix_settings.length_beats = 2.0;
        let id = app.ui.project.add_track(TrackKind::Audio);
        let track = app.ui.project.find_track_mut(id).unwrap();
        track.gain = 2.0;
        track.clips.push(Clip {
            id: Uuid::new_v4(),
            name: "Immutable source".into(),
            start_beat: 0.0,
            length_beats: 2.0,
            source_offset_beats: 0.0,
            locked: false,
            source_clip: None,
            audio_edit: Default::default(),
            warp_source: None,
            midi_controls: Vec::new(),
            content: ClipContent::Audio {
                path: "mix-source.wav".into(),
                peaks: Vec::new(),
                source_duration_seconds: 1.0,
            },
        });
        app
    }

    fn await_mix(app: &mut App) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.mix_jobs.pending() {
            assert!(
                Instant::now() < deadline,
                "Mix worker did not finish: {}",
                app.message
            );
            app.events();
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(app.ui.mix_report().is_some(), "{}", app.message);
    }

    #[test]
    fn measured_suggestions_apply_once_and_reset_preserves_later_arrangement() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = fixture(directory.path());
        let bytes = std::fs::read(directory.path().join("mix-source.wav")).unwrap();
        let before = serde_json::to_value(&app.ui.project).unwrap();
        let ctx = egui::Context::default();
        app.ui.assistant_modal = noctave_lab::ui::AssistantModal::Mix;
        crate::tests::click_assistant_for_test(&mut app, &ctx, "Analyze Mix");
        assert!(app.mix_jobs.pending());
        await_mix(&mut app);
        assert!(app.ui.mix_report().unwrap().master.peak_db.unwrap() > 0.0);
        assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), before);
        assert!(!app.ui.mix_selected().is_empty());
        crate::tests::click_assistant_for_test(&mut app, &ctx, "Apply to Mixer");
        assert!(app.applied_mix.is_some());
        assert_eq!(app.ui.workspace, noctave_lab::ui::WorkspaceTab::Mixing);
        assert_eq!(app.ui.assistant_modal, noctave_lab::ui::AssistantModal::None);
        assert!(app.sync_needed);
        let changed_gain = app.ui.project.tracks[0].gain;
        assert!(changed_gain < 2.0 || !app.ui.project.master_effects.is_empty());
        // The reset restores just the mixer, retaining subsequent editorial changes.
        app.ui.project.tracks[0].clips[0].name = "Renamed after Apply".into();
        app.reset_mix();
        assert_eq!(app.ui.project.tracks[0].gain, 2.0);
        assert!(app.ui.project.master_effects.is_empty());
        assert_eq!(
            app.ui.project.tracks[0].clips[0].name,
            "Renamed after Apply"
        );
        assert_eq!(
            std::fs::read(directory.path().join("mix-source.wav")).unwrap(),
            bytes
        );
    }

    #[test]
    fn stale_file_or_mixer_cannot_apply_and_cancelled_request_cannot_publish() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = fixture(directory.path());
        app.analyze_mix();
        await_mix(&mut app);
        let selected = app.ui.mix_selected();
        app.ui.project.tracks[0].pan = 0.1;
        let before = serde_json::to_value(&app.ui.project).unwrap();
        app.apply_mix(&selected);
        assert!(app.applied_mix.is_none());
        assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), before);
        app.ui.project.tracks[0].pan = 0.0;
        let report = app.ui.mix_report().unwrap().clone();
        std::fs::OpenOptions::new()
            .append(true)
            .open(directory.path().join("mix-source.wav"))
            .unwrap()
            .write_all(b"changed")
            .unwrap();
        assert!(!app.mix_report_current(&report));
        let (old, _) = app.mix_jobs.start();
        app.cancel_mix();
        let (new, _) = app.mix_jobs.start();
        app.finish_mix(old, app.ui.project.id, Ok(Box::new(report)));
        assert!(app.mix_jobs.pending());
        assert!(app.mix_jobs.finish(new));
    }

    #[test]
    fn reset_refuses_to_overwrite_manual_mix_and_saved_locks_roundtrip() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = fixture(directory.path());
        app.analyze_mix();
        await_mix(&mut app);
        let selected = app.ui.mix_selected();
        app.apply_mix(&selected);
        app.ui.project.tracks[0].gain = 0.73;
        app.reset_mix();
        assert_eq!(app.ui.project.tracks[0].gain, 0.73);
        app.ui.project.tracks[0].mix_locks.eq = true;
        app.ui.project.master_mix_locks.gain = true;
        let json = serde_json::to_value(&app.ui.project).unwrap();
        let loaded: Project = serde_json::from_value(json).unwrap();
        assert!(loaded.tracks[0].mix_locks.eq && loaded.master_mix_locks.gain);
        // Existing projects migrate without new fields.
        let mut legacy = serde_json::to_value(Project::new()).unwrap();
        legacy.as_object_mut().unwrap().remove("mix_settings");
        legacy.as_object_mut().unwrap().remove("master_mix_locks");
        serde_json::from_value::<Project>(legacy)
            .unwrap()
            .validate()
            .unwrap();
    }

    #[test]
    fn snapshot_cancellation_retains_barrier_and_busy_continuation_clears_ui() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = fixture(directory.path());
        app.snapshot = Some(SnapshotAction::Mix);
        app.ui.set_mix_pending(true);
        app.cancel_mix();
        assert!(matches!(app.snapshot, Some(SnapshotAction::CancelledMix)));
        assert!(!app.ui.mix_pending());
        app.request_mix_analysis();
        assert!(matches!(app.snapshot, Some(SnapshotAction::CancelledMix)));
        assert!(!app.mix_jobs.pending());
        app.snapshot = None;
        app.ui.set_mix_pending(true);
        let _ = app.analysis_jobs.start();
        app.analyze_mix();
        assert!(!app.ui.mix_pending());
    }

    #[test]
    fn apply_is_one_keyboard_undo_and_original_allows_empty_selection() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = fixture(directory.path());
        let before = serde_json::to_value(&app.ui.project).unwrap();
        app.analyze_mix();
        await_mix(&mut app);
        app.ui.set_mix_result(Ok({
            let mut report = app.ui.mix_report().unwrap().clone();
            report.suggestions.clear();
            report
        }));
        app.preview_mix(false);
        assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), before);
        app.analyze_mix();
        await_mix(&mut app);
        let selected = app.ui.mix_selected();
        app.apply_mix(&selected);
        let ctx = egui::Context::default();
        let modifiers = egui::Modifiers {
            ctrl: true,
            command: true,
            ..Default::default()
        };
        let mut actions = Vec::new();
        let _ = ctx.run(
            egui::RawInput {
                focused: true,
                modifiers,
                events: vec![egui::Event::Key {
                    key: egui::Key::Z,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                }],
                ..Default::default()
            },
            |ctx| {
                actions = app.ui.show(ctx, &AudioView::default());
            },
        );
        for action in actions {
            app.perform(action);
        }
        assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), before);
        assert!(!app.ui.mix_applied());
    }
}
