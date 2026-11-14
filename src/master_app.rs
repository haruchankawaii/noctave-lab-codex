//! Worker-owned mastering reports and reversible audition of master-only edits.
use super::*;

pub(super) struct AppliedMaster {
    before: Project,
    after: Project,
}

fn master_signature(project: &Project) -> String {
    serde_json::to_string(&(
        project.id,
        project.master_gain,
        &project.master_effects,
        &project.master_mix_locks,
        &project.master_settings.locks,
    ))
    .unwrap_or_default()
}

impl AppliedMaster {
    pub(super) fn restored(&self, project: &Project) -> bool {
        master_signature(project) == master_signature(&self.before)
    }
}

impl App {
    fn snapshot_master_action(&mut self, action: SnapshotAction) -> bool {
        if self.mix_busy() || self.mix_jobs.pending() {
            self.ui.set_master_message(
                "Finish recording or the active analysis/render before mastering".into(),
            );
            return true;
        }
        if self.engine.is_none()
            || !self
                .ui
                .project
                .tracks
                .iter()
                .any(|track| track.plugin.is_some())
        {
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
            self.ui.set_master_pending(true);
            self.ui.set_master_message(
                "Checking the current instrument state before mastering…".into(),
            );
            engine.request_states();
        }
        true
    }

    pub(super) fn request_master(&mut self, auto: bool) {
        if !self.snapshot_master_action(SnapshotAction::Master(auto)) {
            self.generate_master(auto);
        }
    }

    pub(super) fn request_master_preview(
        &mut self,
        candidate: Option<usize>,
        selected: Vec<usize>,
    ) {
        if !self.snapshot_master_action(SnapshotAction::MasterPreview(candidate, selected.clone()))
        {
            self.preview_master(candidate, &selected);
        }
    }

    pub(super) fn request_master_apply(&mut self, candidate: usize, selected: Vec<usize>) {
        if !self.snapshot_master_action(SnapshotAction::MasterApply(candidate, selected.clone())) {
            self.apply_master(candidate, &selected);
        }
    }

    pub(super) fn generate_master(&mut self, auto: bool) {
        if self.mix_busy() || self.mix_jobs.pending() {
            self.ui.set_master_pending(false);
            self.ui.set_master_message(
                "Finish recording or the active analysis/render before mastering".into(),
            );
            return;
        }
        self.stop_idea_preview(true);
        self.cache_activity();
        let project = self.ui.project.clone();
        let directory = self.directory.clone();
        let (request, cancelled) = self.master_jobs.start();
        self.ui.set_master_pending(true);
        self.ui.set_master_message(
            if auto {
                "Rendering and measuring four Auto Master candidates…"
            } else {
                "Analyzing stereo output and measuring the proposed master…"
            }
            .into(),
        );
        let (tx, rx) = mpsc::channel();
        self.jobs.push(rx);
        std::thread::spawn(move || {
            let signature = master_assistant::input_signature(&project, &directory);
            let result = if auto {
                master_assistant::generate_cancellable(&project, &directory, &cancelled)
            } else {
                master_assistant::analyze_cancellable(&project, &directory, &cancelled)
            }
            .and_then(|preview| {
                if cancelled.load(Ordering::Relaxed) {
                    Err("Mastering cancelled; source audio and current master preserved".into())
                } else if signature != preview.signature
                    || signature != master_assistant::input_signature(&project, &directory)
                {
                    Err(
                        "Audio assets or mastering context changed during analysis. Analyze again."
                            .into(),
                    )
                } else {
                    Ok(Box::new(preview))
                }
            });
            let _ = tx.send(JobResult::Master {
                request,
                project: project.id,
                result,
            });
        });
    }

    pub(super) fn cancel_master(&mut self) {
        if matches!(
            self.snapshot,
            Some(
                SnapshotAction::Master(_)
                    | SnapshotAction::MasterPreview(_, _)
                    | SnapshotAction::MasterApply(_, _)
            )
        ) {
            // Untagged engine completions must retain their serialization barrier.
            self.snapshot = Some(SnapshotAction::CancelledMix);
        }
        self.master_jobs.cancel();
        self.ui.set_master_pending(false);
        self.ui.set_master_message(
            "Mastering cancelled; current master and previous report preserved".into(),
        );
    }

    fn master_current(&self, preview: &master_assistant::MasterPreview) -> bool {
        preview.signature == master_assistant::input_signature(&self.ui.project, &self.directory)
            && preview.project_signature == master_assistant::project_signature(&self.ui.project)
    }

    pub(super) fn finish_master(
        &mut self,
        request: Uuid,
        project: Uuid,
        result: Result<Box<master_assistant::MasterPreview>, String>,
    ) {
        if !self.master_jobs.finish(request) {
            return;
        }
        if project != self.ui.project.id {
            self.ui.set_master_pending(false);
            return;
        }
        match result {
            Ok(preview) if self.master_current(&preview) => {
                self.ui.set_master_result(Ok(*preview));
                self.message =
                    "Mastering proposals rendered and measured. Compare A/B before Apply.".into();
            }
            Ok(_) => self.ui.set_master_result(Err(
                "The mix, range, master controls, locks or assets changed. Analyze again.".into(),
            )),
            Err(error) => self.ui.set_master_result(Err(error)),
        }
    }

    fn reviewed_master(
        &self,
        candidate: Option<usize>,
        selected: &[usize],
    ) -> Result<Project, String> {
        if self.mix_busy() || self.mix_jobs.pending() {
            return Err(
                "Finish recording or analysis before comparing or applying mastering".into(),
            );
        }
        let preview = self.ui.master_preview().ok_or("Analyze the master first")?;
        if !self.master_current(preview) {
            return Err(
                "This mastering report is stale. Analyze again before comparing or applying."
                    .into(),
            );
        }
        match candidate {
            None => Ok(self.ui.project.clone()),
            Some(index) => {
                master_assistant::apply_selected(&self.ui.project, preview, index, selected)
            }
        }
    }

    pub(super) fn preview_master(&mut self, candidate: Option<usize>, selected: &[usize]) {
        let project = match self.reviewed_master(candidate, selected) {
            Ok(project) => project,
            Err(error) => {
                self.ui.set_master_message(error);
                return;
            }
        };
        let preview = self.ui.master_preview().expect("Reviewed mastering report");
        let range = [preview.settings.start_beat, preview.settings.end_beat()];
        let label = candidate.map_or_else(
            || "A · current master".into(),
            |index| {
                format!(
                    "B · {} · selected processing",
                    preview.candidates[index].target.label()
                )
            },
        );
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
            self.ui.set_master_message("Open Audio settings to hear mastering A/B. Analysis and Apply remain available offline.".into());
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
                    mix: false,
                    auto_mix: false,
                    master: true,
                });
                self.ui.set_master_previewing(true);
                self.ui.set_master_preview_mode(candidate.is_some());
                self.sync_needed = false;
                self.ui.set_master_message(label);
            }
            Err(error) => {
                engine.seek(position);
                if playing {
                    engine.play();
                }
                self.ui.set_master_message(error);
            }
        }
    }

    pub(super) fn stop_master_preview(&mut self) {
        if self.idea_preview.is_some_and(|preview| preview.master) {
            self.stop_idea_preview(true);
        }
        self.ui.set_master_previewing(false);
    }

    pub(super) fn apply_master(&mut self, candidate: usize, selected: &[usize]) {
        let project = match self.reviewed_master(Some(candidate), selected) {
            Ok(project) => project,
            Err(error) => {
                self.ui.set_master_message(error);
                return;
            }
        };
        if master_signature(&project) == master_signature(&self.ui.project) {
            self.ui
                .set_master_message("No selected processing changes the current master".into());
            return;
        }
        let label = self.ui.master_preview().unwrap().candidates[candidate]
            .target
            .label();
        self.stop_idea_preview(true);
        self.ui.checkpoint();
        self.applied_master = Some(AppliedMaster {
            before: self.ui.project.clone(),
            after: project.clone(),
        });
        self.ui.project = project;
        self.ui.project_changed();
        self.ui.set_master_applied(true);
        self.sync_needed = true;
        self.ui.set_master_message(format!(
            "{label} processing applied as one Undo. Analyze again to measure the resulting master."
        ));
    }

    pub(super) fn reset_master(&mut self) {
        if self.mix_busy() || self.mix_jobs.pending() {
            self.ui.set_master_message(
                "Finish recording or analysis before resetting mastering".into(),
            );
            return;
        }
        let Some(applied) = &self.applied_master else {
            return;
        };
        if master_signature(&self.ui.project) != master_signature(&applied.after) {
            self.ui.set_master_message("Master controls or locks changed after Apply. Reset preserves those edits; use Undo to review history.".into());
            return;
        }
        let mut project = self.ui.project.clone();
        project.master_gain = applied.before.master_gain;
        project.master_effects = applied.before.master_effects.clone();
        if let Err(error) = project.validate() {
            self.ui.set_master_message(error);
            return;
        }
        self.stop_idea_preview(true);
        self.ui.checkpoint();
        self.ui.project = project;
        self.ui.project_changed();
        self.applied_master = None;
        self.ui.set_master_applied(false);
        self.sync_needed = true;
        self.ui.set_master_message(
            "Applied mastering reset as one Undo; current tracks, clips and notes preserved."
                .into(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(directory: &Path) -> App {
        let mut app = crate::tests::offline_app(directory);
        let path = directory.join("master-source.wav");
        let mut writer = hound::WavWriter::create(
            &path,
            hound::WavSpec {
                channels: 2,
                sample_rate: 48000,
                bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float,
            },
        )
        .unwrap();
        for index in 0..48000 {
            let value = (std::f32::consts::TAU * 997.0 * index as f32 / 48000.0).sin() * 0.05;
            writer.write_sample(value).unwrap();
            writer.write_sample(value).unwrap();
        }
        writer.finalize().unwrap();
        let track = app.ui.project.add_track(TrackKind::Audio);
        app.ui
            .project
            .add_recorded_audio(&path, track, 0.0, None)
            .unwrap();
        app.ui.project.master_settings.length_beats = 2.0;
        app
    }

    fn await_master(app: &mut App) {
        let deadline = Instant::now() + Duration::from_secs(30);
        while app.master_jobs.pending() {
            assert!(Instant::now() < deadline, "Master worker timeout");
            app.events();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            app.ui.master_preview().is_some(),
            "{}",
            app.ui.master_message()
        );
    }

    #[test]
    fn master_apply_is_one_undo_and_reset_preserves_later_track_and_clip_edits() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = fixture(directory.path());
        let source = std::fs::read(directory.path().join("master-source.wav")).unwrap();
        let before = serde_json::to_value(&app.ui.project).unwrap();
        app.request_master(true);
        await_master(&mut app);
        assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), before);
        app.perform(UiAction::ApplyAutoMaster { candidate: 1 });
        assert!(!app.ui.project.master_effects.is_empty());
        crate::tests::undo_project_for_test(&mut app);
        assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), before);
        app.perform(UiAction::ProjectChanged);
        assert!(!app.ui.master_applied());
        app.perform(UiAction::ApplyAutoMaster { candidate: 1 });
        app.ui.project.tracks[0].gain = 0.8;
        app.ui.project.tracks[0].clips[0].name = "Later clip edit".into();
        let arrangement = serde_json::to_value(&app.ui.project.tracks).unwrap();
        app.perform(UiAction::ResetMaster);
        assert!(app.ui.project.master_effects.is_empty());
        assert_eq!(
            serde_json::to_value(&app.ui.project.tracks).unwrap(),
            arrangement
        );
        assert_eq!(
            std::fs::read(directory.path().join("master-source.wav")).unwrap(),
            source
        );
    }

    #[test]
    fn master_stale_results_cancellation_and_manual_master_edits_are_preserved() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = fixture(directory.path());
        app.request_master(false);
        await_master(&mut app);
        let before = serde_json::to_value(&app.ui.project).unwrap();
        app.ui.project.tracks[0].pan = 0.2;
        app.perform(UiAction::ApplyAutoMaster { candidate: 0 });
        assert!(app.ui.master_message().contains("stale"));
        assert!(app.ui.project.master_effects.is_empty());
        app.ui.project.tracks[0].pan = 0.0;
        app.perform(UiAction::ApplyAutoMaster { candidate: 0 });
        app.ui.project.master_gain = 0.8;
        let edited = serde_json::to_value(&app.ui.project).unwrap();
        app.perform(UiAction::ResetMaster);
        assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), edited);
        app.snapshot = Some(SnapshotAction::MasterPreview(Some(0), vec![0]));
        app.ui.set_master_pending(true);
        app.cancel_master();
        assert!(matches!(app.snapshot, Some(SnapshotAction::CancelledMix)));
        assert!(!app.ui.master_pending());
        let (old, token) = app.master_jobs.start();
        app.cancel_master();
        assert!(token.load(Ordering::Relaxed));
        let (new, _) = app.master_jobs.start();
        app.finish_master(old, app.ui.project.id, Err("old worker".into()));
        assert!(app.master_jobs.pending());
        app.finish_master(
            new,
            app.ui.project.id,
            Err("cancelled current worker".into()),
        );
        assert!(!app.master_jobs.pending());
        assert_ne!(before, edited);
    }

    #[test]
    fn new_project_cancels_master_snapshot_and_blocks_export_snapshot_continuation() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = fixture(directory.path());
        app.ui.dirty = false;
        app.snapshot = Some(SnapshotAction::Master(true));
        app.ui.set_master_pending(true);
        app.perform(UiAction::New);
        assert!(matches!(app.snapshot, Some(SnapshotAction::CancelledMix)));
        assert!(!app.ui.master_pending());
        app.snapshot = None;
        app.snapshot = Some(SnapshotAction::ExportBundle(
            directory.path().join("stems"),
            export::ExportKind::Stems,
            export::ExportOptions::default(),
        ));
        app.perform(UiAction::CancelExport);
        assert!(matches!(app.snapshot, Some(SnapshotAction::CancelledMix)));
        assert!(!directory.path().join("stems").exists());
    }

    #[test]
    #[ignore = "requires DAW_TEST_AUDIO_SETTINGS and a Windows audio output"]
    fn real_audio_master_a_b_restores_transport_and_preserves_project_and_sources() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = fixture(directory.path());
        app.request_master(true);
        await_master(&mut app);
        let path =
            PathBuf::from(std::env::var("DAW_TEST_AUDIO_SETTINGS").expect("audio settings path"));
        let settings: AudioSettings =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        app.settings = settings.clone();
        let engine = Engine::new(settings).unwrap();
        engine.update_project(&app.ui.project, &app.directory);
        app.engine = Some(engine);
        let before = serde_json::to_value(&app.ui.project).unwrap();
        let source = std::fs::read(directory.path().join("master-source.wav")).unwrap();
        app.engine.as_ref().unwrap().seek(0.5);
        std::thread::sleep(Duration::from_millis(100));
        let position = app.position();
        app.perform(UiAction::PreviewMaster {
            candidate: None,
            selected: vec![],
        });
        assert!(app.idea_preview.is_some(), "{}", app.ui.master_message());
        let first = app.idea_preview.unwrap();
        let selected = app.ui.master_preview().unwrap().candidates[1]
            .changes
            .iter()
            .map(|change| change.id)
            .collect();
        app.perform(UiAction::PreviewMaster {
            candidate: Some(1),
            selected,
        });
        let second = app.idea_preview.unwrap();
        assert_eq!(first.position, second.position);
        assert_eq!(first.playing, second.playing);
        assert!(second.master);
        app.perform(UiAction::StopMasterPreview);
        std::thread::sleep(Duration::from_millis(150));
        assert!(!app.engine.as_ref().unwrap().status().playing);
        assert!((app.position() - position).abs() < 0.1);
        let selected = app.ui.master_preview().unwrap().candidates[2]
            .changes
            .iter()
            .map(|change| change.id)
            .collect();
        app.perform(UiAction::PreviewMaster {
            candidate: Some(2),
            selected,
        });
        let deadline = Instant::now() + Duration::from_secs(6);
        let mut maximum = 0.0_f32;
        while app.idea_preview.is_some() && Instant::now() < deadline {
            app.events();
            maximum = maximum.max(app.engine.as_ref().unwrap().status().output_peak);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(app.idea_preview.is_none(), "Master A/B did not finish");
        assert!(maximum > 0.005, "Master A/B had no actual output");
        app.engine.as_ref().unwrap().seek(4.0);
        app.engine.as_ref().unwrap().play();
        app.engine.as_ref().unwrap().flush().unwrap();
        app.events();
        let selected = app.ui.master_preview().unwrap().candidates[0]
            .changes
            .iter()
            .map(|change| change.id)
            .collect();
        app.perform(UiAction::PreviewMaster {
            candidate: Some(0),
            selected,
        });
        assert!(app.idea_preview.unwrap().playing);
        let deadline = Instant::now() + Duration::from_secs(6);
        while app.idea_preview.is_some() && Instant::now() < deadline {
            app.events();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(app.idea_preview.is_none());
        app.engine.as_ref().unwrap().flush().unwrap();
        assert!(app.engine.as_ref().unwrap().status().playing);
        assert!(app.position() >= 4.0);
        app.engine.as_ref().unwrap().pause();
        assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), before);
        assert_eq!(
            std::fs::read(directory.path().join("master-source.wav")).unwrap(),
            source
        );
    }
}
