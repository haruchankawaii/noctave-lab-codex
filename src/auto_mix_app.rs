//! Worker-owned Auto Mix alternatives and reversible playback of chosen graphs.
//! Editorial state changes only after an explicit, freshly validated Apply.
use super::*;

impl App {
    pub(super) fn request_auto_mix(&mut self) {
        if !self.snapshot_mix_action(SnapshotAction::AutoMix) {
            self.generate_auto_mix();
        }
    }

    pub(super) fn request_auto_mix_preview(&mut self, candidate: Option<usize>) {
        if !self.snapshot_mix_action(SnapshotAction::AutoMixPreview(candidate)) {
            self.preview_auto_mix(candidate);
        }
    }

    pub(super) fn request_auto_mix_apply(&mut self, candidate: usize) {
        if !self.snapshot_mix_action(SnapshotAction::AutoMixApply(candidate)) {
            self.apply_auto_mix(candidate);
        }
    }

    pub(super) fn generate_auto_mix(&mut self) {
        if self.auto_mix_jobs.pending() {
            self.ui
                .set_auto_mix_message("Auto Mix is already generating alternatives".into());
            return;
        }
        if self.mix_busy() || self.mix_jobs.pending() {
            // A VST snapshot may finish after the user starts another activity.
            // Its continuation must clear the pending UI instead of stranding it.
            self.ui.set_auto_mix_pending(false);
            self.ui.set_auto_mix_message(
                "Finish recording or the active analysis/render before generating Auto Mix".into(),
            );
            return;
        }
        self.stop_idea_preview(true);
        self.cache_activity();
        let project = self.ui.project.clone();
        let directory = self.directory.clone();
        let (request, cancelled) = self.auto_mix_jobs.start();
        self.ui.set_auto_mix_pending(true);
        self.ui.set_auto_mix_message("Rendering Natural, Punchy and Wide mixes…".into());
        let (tx, rx) = mpsc::channel();
        self.jobs.push(rx);
        std::thread::spawn(move || {
            let result = (|| {
                if cancelled.load(Ordering::Relaxed) {
                    return Err("Auto Mix generation cancelled".into());
                }
                let signature = auto_mix::input_signature(&project, &directory);
                let preview = auto_mix::generate_cancellable(&project, &directory, &cancelled)?;
                if cancelled.load(Ordering::Relaxed) {
                    return Err("Auto Mix generation cancelled".into());
                }
                if preview.signature != signature
                    || signature != auto_mix::input_signature(&project, &directory)
                {
                    return Err("Audio assets or Auto Mix context changed during generation. Generate again.".into());
                }
                Ok(Box::new(preview))
            })();
            let _ = tx.send(JobResult::AutoMix {
                request,
                project: project.id,
                result,
            });
        });
    }

    pub(super) fn cancel_auto_mix(&mut self) {
        if matches!(
            self.snapshot,
            Some(
                SnapshotAction::AutoMix
                    | SnapshotAction::AutoMixPreview(_)
                    | SnapshotAction::AutoMixApply(_)
            )
        ) {
            // StateSnapshotComplete is untagged. Retain its serialization barrier
            // so an old completion cannot run a subsequently requested action.
            self.snapshot = Some(SnapshotAction::CancelledMix);
        }
        self.auto_mix_jobs.cancel();
        self.ui.set_auto_mix_pending(false);
        self.ui.set_auto_mix_message(
            "Auto Mix generation cancelled; current mix and previous alternatives are preserved"
                .into(),
        );
    }

    pub(super) fn finish_auto_mix(
        &mut self,
        request: Uuid,
        project: Uuid,
        result: Result<Box<auto_mix::AutoMixPreview>, String>,
    ) {
        if !self.auto_mix_jobs.finish(request) {
            return;
        }
        if project != self.ui.project.id {
            self.ui.set_auto_mix_pending(false);
            return;
        }
        match result {
            Ok(preview) if self.auto_mix_current(&preview) => {
                self.ui.set_auto_mix_result(Ok(*preview));
                self.message = "Auto Mix alternatives rendered and measured. Compare A/B, then Apply the starting point you prefer.".into();
            }
            Ok(_) => self.ui.set_auto_mix_result(Err("Mix, scope, section intent, locks or audio assets changed during generation. Generate again.".into())),
            Err(error) => self.ui.set_auto_mix_result(Err(error)),
        }
    }

    fn auto_mix_current(&self, preview: &auto_mix::AutoMixPreview) -> bool {
        preview.signature == auto_mix::input_signature(&self.ui.project, &self.directory)
            && preview.baseline.signature == auto_mix::project_signature(&self.ui.project)
    }

    fn reviewed_auto_mix(&self, candidate: Option<usize>) -> Result<Project, String> {
        if self.mix_busy() || self.mix_jobs.pending() {
            return Err(
                "Finish recording or analysis before comparing or applying Auto Mix".into(),
            );
        }
        let preview = self
            .ui
            .auto_mix_preview()
            .ok_or("Generate Auto Mix alternatives first")?;
        if !self.auto_mix_current(preview) {
            return Err("These Auto Mix alternatives are stale. Generate again before comparing or applying.".into());
        }
        match candidate {
            Some(index) => auto_mix::apply_candidate(&self.ui.project, preview, index),
            None => Ok(self.ui.project.clone()),
        }
    }

    pub(super) fn preview_auto_mix(&mut self, candidate: Option<usize>) {
        let project = match self.reviewed_auto_mix(candidate) {
            Ok(project) => project,
            Err(error) => {
                self.ui.set_auto_mix_message(error);
                return;
            }
        };
        let preview = self
            .ui
            .auto_mix_preview()
            .expect("Reviewed Auto Mix exists");
        let settings = &preview.baseline.settings;
        let range = [settings.start_beat, settings.end_beat()];
        let label = match candidate {
            Some(index) => format!("B · {} candidate", preview.candidates[index].style.label()),
            None => "A · current mix".into(),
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
            self.ui.set_auto_mix_message("Open Audio settings to hear Auto Mix A/B. Generation and Apply remain available offline.".into());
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
                    auto_mix: true,
                    master: false,
                });
                self.ui.set_auto_mix_previewing(true);
                self.ui.set_auto_mix_preview_mode(candidate.is_some());
                self.sync_needed = false;
                self.ui.set_auto_mix_message(label);
            }
            Err(error) => {
                engine.seek(position);
                if playing {
                    engine.play();
                }
                self.ui.set_auto_mix_message(error);
            }
        }
    }

    pub(super) fn stop_auto_mix_preview(&mut self) {
        if self.idea_preview.is_some_and(|preview| preview.auto_mix) {
            self.stop_idea_preview(true);
        }
        self.ui.set_auto_mix_previewing(false);
    }

    pub(super) fn apply_auto_mix(&mut self, index: usize) {
        let project = match self.reviewed_auto_mix(Some(index)) {
            Ok(project) => project,
            Err(error) => {
                self.ui.set_auto_mix_message(error);
                return;
            }
        };
        let preview = self
            .ui
            .auto_mix_preview()
            .expect("Reviewed Auto Mix exists");
        let candidate = &preview.candidates[index];
        if candidate.changes.is_empty() {
            self.ui.set_auto_mix_message(format!(
                "{} has no applicable corrections; the current mix is already this starting point",
                candidate.style.label()
            ));
            return;
        }
        let label = candidate.style.label();
        self.commit_assisted_mix(project, &format!("{label} Auto Mix applied to the mixer."));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn fixture(directory: &Path) -> App {
        let path = directory.join("auto-mix-source.wav");
        let mut writer = hound::WavWriter::create(
            &path,
            hound::WavSpec {
                channels: 2,
                sample_rate: 48_000,
                bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float,
            },
        )
        .unwrap();
        for index in 0..48_000 {
            let mut value = (std::f32::consts::TAU * 780.0 * index as f32 / 48_000.0).sin() * 0.04;
            if (6000..6008).contains(&index) || (30_000..30_008).contains(&index) {
                value = 0.9;
            }
            writer.write_sample(value).unwrap();
            writer.write_sample(value).unwrap();
        }
        writer.finalize().unwrap();
        let mut app = crate::tests::offline_app(directory);
        app.ui.project.mix_settings.length_beats = 2.0;
        for name in ["Guitar A", "Guitar B"] {
            let id = app.ui.project.add_track(TrackKind::Audio);
            let track = app.ui.project.find_track_mut(id).unwrap();
            track.name = name.into();
            track.role = Some("guitar".into());
            track.clips.push(Clip {
                id: Uuid::new_v4(),
                name: "Immutable take".into(),
                start_beat: 0.0,
                length_beats: 2.0,
                source_offset_beats: 0.0,
                locked: true,
                source_clip: None,
                audio_edit: Default::default(),
                warp_source: None,
                midi_controls: Vec::new(),
                content: ClipContent::Audio {
                    path: "auto-mix-source.wav".into(),
                    peaks: Vec::new(),
                    source_duration_seconds: 1.0,
                },
            });
        }
        let mut verse = model::SongSection::new("Verse", 0.0, 1.0);
        verse.design.energy = 0.25;
        let mut chorus = model::SongSection::new("Chorus", 1.0, 1.0);
        chorus.design.energy = 0.85;
        app.ui.project.sections = vec![verse, chorus];
        app
    }

    fn await_auto_mix(app: &mut App) {
        let deadline = Instant::now() + Duration::from_secs(30);
        while app.auto_mix_jobs.pending() {
            assert!(
                Instant::now() < deadline,
                "Auto Mix did not finish: {}",
                app.message
            );
            app.events();
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(app.ui.auto_mix_preview().is_some(), "{}", app.message);
    }

    fn keyboard_undo(app: &mut App) {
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
                    physical_key: Some(egui::Key::Z),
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
    }

    #[test]
    #[ignore = "Requires a working Windows audio output device; run serially"]
    fn real_audio_auto_mix_a_b_restores_transport_and_preserves_project_and_sources() {
        fn wait_for_output(app: &mut App, finish: bool) {
            let deadline = Instant::now() + Duration::from_secs(6);
            let mut audible = false;
            while app.idea_preview.is_some() && Instant::now() < deadline {
                let status = app.engine.as_ref().unwrap().status();
                audible |= status.position_beats < 2.0 && status.output_peak > 0.001;
                app.events();
                if audible && !finish {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(audible, "Auto Mix A/B produced no output: {}", app.message);
            if finish {
                assert!(app.idea_preview.is_none(), "Auto Mix A/B did not finish");
                assert!(!app.ui.auto_mix_previewing());
            } else {
                assert!(
                    app.idea_preview.is_some(),
                    "Auto Mix A/B ended before switching"
                );
            }
            app.engine.as_ref().unwrap().flush().unwrap();
        }

        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let local_settings = root.join("dist/audio-settings.json");
        let settings_path = std::env::var_os("DAW_TEST_AUDIO_SETTINGS")
            .map(PathBuf::from)
            .or_else(|| local_settings.exists().then_some(local_settings));
        let settings = settings_path.map_or_else(AudioSettings::default, |path| {
            serde_json::from_slice::<AudioSettings>(&std::fs::read(path).unwrap()).unwrap()
        });
        let directory = tempfile::tempdir().unwrap();
        let mut app = fixture(directory.path());
        app.request_auto_mix();
        await_auto_mix(&mut app);
        let original = serde_json::to_value(&app.ui.project).unwrap();
        let source = directory.path().join("auto-mix-source.wav");
        let original_bytes = std::fs::read(&source).unwrap();
        let assert_preserved = |app: &App| {
            assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), original);
            assert_eq!(std::fs::read(&source).unwrap(), original_bytes);
            assert_eq!(app.playback_start, 14.0);
            assert!(app.applied_mix.is_none());
        };

        app.engine = Some(Engine::new(settings).unwrap());
        app.sync();
        app.engine.as_ref().unwrap().pause();
        // The fixture ends at beat 2, so a restored beat-4 transport is silent.
        // An observed peak in the analysis range must come from temporary A/B.
        app.engine.as_ref().unwrap().seek(4.0);
        app.engine.as_ref().unwrap().flush().unwrap();
        app.events();
        app.playback_start = 14.0;

        for candidate in [None, Some(1), Some(2)] {
            app.perform(UiAction::PreviewAutoMix { candidate });
            assert!(
                app.ui.auto_mix_previewing(),
                "{}",
                app.ui.auto_mix_message()
            );
            wait_for_output(&mut app, true);
            assert!(!app.engine.as_ref().unwrap().status().playing);
            assert!((app.position() - 4.0).abs() < 0.01);
            assert_preserved(&app);
        }

        app.perform(UiAction::PreviewAutoMix { candidate: None });
        wait_for_output(&mut app, false);
        let original_audition = app.idea_preview.unwrap();
        app.perform(UiAction::PreviewAutoMix { candidate: Some(2) });
        let switched = app.idea_preview.unwrap();
        assert_ne!(switched.request, original_audition.request);
        assert_eq!(switched.position, original_audition.position);
        assert!(!switched.playing);
        wait_for_output(&mut app, false);
        app.perform(UiAction::StopAutoMixPreview);
        app.engine.as_ref().unwrap().flush().unwrap();
        app.events();
        assert!(app.idea_preview.is_none());
        assert!(!app.ui.auto_mix_previewing());
        assert!(!app.engine.as_ref().unwrap().status().playing);
        assert!((app.position() - 4.0).abs() < 0.01);
        assert_preserved(&app);

        app.engine.as_ref().unwrap().play();
        app.engine.as_ref().unwrap().flush().unwrap();
        app.perform(UiAction::PreviewAutoMix { candidate: Some(1) });
        let resume = app.idea_preview.unwrap();
        assert!(resume.playing);
        wait_for_output(&mut app, true);
        assert!(app.engine.as_ref().unwrap().status().playing);
        assert!(
            (resume.position..resume.position + 0.5).contains(&app.position()),
            "Restored playing transport moved from {} to {}",
            resume.position,
            app.position()
        );
        assert_preserved(&app);
        app.engine.as_ref().unwrap().pause();
        app.engine.as_ref().unwrap().flush().unwrap();
    }

    #[test]
    fn generated_styles_are_transient_and_apply_is_one_keyboard_undo() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = fixture(directory.path());
        let bytes = std::fs::read(directory.path().join("auto-mix-source.wav")).unwrap();
        let before = serde_json::to_value(&app.ui.project).unwrap();
        let ctx = egui::Context::default();
        app.ui.workspace = noctave_lab::ui::WorkspaceTab::Mixing;
        app.ui.show_library = false;
        app.ui.show_inspector = false;
        app.ui.show_bottom_dock = false;
        let (original_pan, original_fader) = first_mixer_thumbs(&mut app, &ctx);
        app.ui.assistant_modal = noctave_lab::ui::AssistantModal::AutoMix;
        crate::tests::click_assistant_for_test(&mut app, &ctx, "Generate Auto Mix");
        assert!(app.auto_mix_jobs.pending());
        await_auto_mix(&mut app);
        let preview = app.ui.auto_mix_preview().unwrap();
        assert_eq!(preview.candidates.len(), 3);
        assert!(
            preview.candidates[1].changes.iter().any(|change| matches!(
                change.change,
                mix_assistant::MixChange::Compression { .. }
            ))
        );
        assert!(
            preview.candidates[2]
                .changes
                .iter()
                .any(|change| matches!(change.change, mix_assistant::MixChange::Pan { .. }))
        );
        assert!(
            preview
                .candidates
                .iter()
                .all(|candidate| candidate.sections.len() == 2)
        );
        assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), before);
        // Offline A/B validates the chosen graph without touching editorial state.
        app.request_auto_mix_preview(None);
        app.request_auto_mix_preview(Some(2));
        assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), before);
        assert!(!app.ui.auto_mix_previewing());
        crate::tests::click_assistant_for_test(&mut app, &ctx, "Wide");
        assert_eq!(app.ui.auto_mix_selected_candidate, 2);
        crate::tests::click_assistant_for_test(&mut app, &ctx, "Apply to Mixer");
        assert!(app.applied_mix.is_some());
        assert!(app.ui.mix_applied());
        assert!(app.ui.project.tracks[0].pan < -0.1);
        assert!(app.ui.project.tracks[1].pan > 0.1);
        assert!(app.ui.project.tracks[0].gain < 1.0);
        let (pan, fader) = first_mixer_thumbs(&mut app, &ctx);
        assert!(pan < original_pan - 3.0, "The mixer should move the pan knob left");
        assert!(fader > original_fader + 3.0, "The mixer should lower the gain fader");
        assert!(app.sync_needed);
        assert_ne!(serde_json::to_value(&app.ui.project).unwrap(), before);
        assert_eq!(
            std::fs::read(directory.path().join("auto-mix-source.wav")).unwrap(),
            bytes
        );
        keyboard_undo(&mut app);
        assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), before);
        assert!(!app.ui.mix_applied());
    }

    fn first_mixer_thumbs(app: &mut App, ctx: &egui::Context) -> (f32, f32) {
        let (_, output) = crate::tests::assistant_test_frame(app, ctx, Vec::new());
        let label = output.shapes.iter().find_map(|clipped| {
            let egui::Shape::Text(text) = &clipped.shape else { return None };
            (text.galley.text() == "PAN" && clipped.clip_rect.contains(text.pos))
                .then_some(text.pos + text.galley.size() * 0.5)
        }).expect("The first mixer strip should be visible");
        let pan = output.shapes.iter().find_map(|clipped| {
            let egui::Shape::Circle(circle) = &clipped.shape else { return None };
            (circle.radius == 5.0
                && circle.fill == noctave_lab::theme::SURFACE_WHITE
                && (circle.center.y - label.y).abs() < 2.0
                && (15.0..=105.0).contains(&(circle.center.x - label.x)))
                .then_some(circle.center.x)
        }).expect("The first mixer strip should paint its pan knob");
        let fader = output.shapes.iter().find_map(|clipped| {
            let egui::Shape::LineSegment { points, stroke } = &clipped.shape else { return None };
            let center = points[0].lerp(points[1], 0.5);
            (stroke.color == noctave_lab::theme::ACCENT_BLUE
                && stroke.width == 1.5
                && ((points[1].x - points[0].x) - 18.0).abs() < 0.1
                && points[0].y == points[1].y
                && center.y > label.y + 34.0
                && (15.0..=105.0).contains(&(center.x - label.x))
                && clipped.clip_rect.contains(center))
                .then_some(center.y)
        }).expect("The first mixer strip should paint its gain fader");
        (pan, fader)
    }

    #[test]
    fn auto_mix_reset_reports_refusal_and_preserves_later_manual_mixer_edit() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = fixture(directory.path());
        app.request_auto_mix();
        await_auto_mix(&mut app);
        app.request_auto_mix_apply(1);
        assert!(app.applied_mix.is_some());
        app.ui.project.tracks[0].gain = 0.73;
        let edited = serde_json::to_value(&app.ui.project).unwrap();
        app.reset_mix();
        assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), edited);
        assert!(app.applied_mix.is_some());
        assert!(app.ui.mix_applied());
        assert!(app.ui.auto_mix_message().contains("changed after Apply"));
        let (request, _) = app.analysis_jobs.start();
        app.reset_mix();
        assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), edited);
        assert!(
            app.ui
                .auto_mix_message()
                .contains("Finish recording or analysis")
        );
        assert!(app.analysis_jobs.finish(request));
    }

    #[test]
    fn auto_mix_reset_restores_only_mixer_and_keeps_later_clip_edits() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = fixture(directory.path());
        let before_mix = mix_app::mixer_signature(&app.ui.project);
        let source_bytes = std::fs::read(directory.path().join("auto-mix-source.wav")).unwrap();
        app.request_auto_mix();
        await_auto_mix(&mut app);
        app.request_auto_mix_apply(1);
        assert!(app.applied_mix.is_some());
        app.ui.project.tracks[0].clips[0].name = "Renamed after Auto Mix".into();
        app.reset_mix();
        assert_eq!(mix_app::mixer_signature(&app.ui.project), before_mix);
        assert_eq!(
            app.ui.project.tracks[0].clips[0].name,
            "Renamed after Auto Mix"
        );
        assert_eq!(
            std::fs::read(directory.path().join("auto-mix-source.wav")).unwrap(),
            source_bytes
        );
        assert!(!app.ui.mix_applied());
        assert!(app.ui.auto_mix_message().contains("mixer changes reset"));
    }

    #[test]
    fn changed_files_locks_and_section_intent_reject_preview_and_apply() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = fixture(directory.path());
        app.request_auto_mix();
        await_auto_mix(&mut app);
        let baseline = app.ui.project.clone();
        app.ui.project.tracks[0].mix_locks.gain = true;
        let locked = serde_json::to_value(&app.ui.project).unwrap();
        app.request_auto_mix_apply(0);
        assert!(app.applied_mix.is_none());
        assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), locked);
        app.ui.project = baseline.clone();
        app.ui.project.sections[1].design.energy = 0.1;
        let changed_section = serde_json::to_value(&app.ui.project).unwrap();
        app.request_auto_mix_apply(2);
        assert!(app.applied_mix.is_none());
        assert_eq!(
            serde_json::to_value(&app.ui.project).unwrap(),
            changed_section
        );
        app.ui.project = baseline;
        std::fs::OpenOptions::new()
            .append(true)
            .open(directory.path().join("auto-mix-source.wav"))
            .unwrap()
            .write_all(b"changed")
            .unwrap();
        let stale = serde_json::to_value(&app.ui.project).unwrap();
        app.request_auto_mix_preview(Some(2));
        app.request_auto_mix_apply(2);
        assert!(app.applied_mix.is_none());
        assert!(!app.ui.auto_mix_previewing());
        assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), stale);
    }

    #[test]
    fn cancelled_worker_identity_cannot_replace_newer_pending_job_or_previous_result() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = fixture(directory.path());
        app.request_auto_mix();
        await_auto_mix(&mut app);
        let previous = app.ui.auto_mix_preview().unwrap().clone();
        let (old, token) = app.auto_mix_jobs.start();
        app.cancel_auto_mix();
        assert!(token.load(Ordering::Relaxed));
        let (new, _) = app.auto_mix_jobs.start();
        app.ui.set_auto_mix_pending(true);
        app.finish_auto_mix(old, app.ui.project.id, Ok(Box::new(previous.clone())));
        assert!(app.auto_mix_jobs.pending());
        assert!(app.ui.auto_mix_pending());
        assert_eq!(
            app.ui.auto_mix_preview().unwrap().signature,
            previous.signature
        );
        app.finish_auto_mix(new, app.ui.project.id, Ok(Box::new(previous)));
        assert!(!app.auto_mix_jobs.pending());
        assert!(!app.ui.auto_mix_pending());
    }

    #[test]
    fn snapshot_cancel_retains_serialization_barrier_and_busy_continuation_clears_pending() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = fixture(directory.path());
        app.snapshot = Some(SnapshotAction::AutoMixApply(1));
        app.ui.set_auto_mix_pending(true);
        app.cancel_auto_mix();
        assert!(matches!(app.snapshot, Some(SnapshotAction::CancelledMix)));
        assert!(!app.ui.auto_mix_pending());
        app.request_auto_mix();
        assert!(matches!(app.snapshot, Some(SnapshotAction::CancelledMix)));
        assert!(!app.auto_mix_jobs.pending());
        app.snapshot = None;
        app.ui.set_auto_mix_pending(true);
        let _ = app.analysis_jobs.start();
        app.generate_auto_mix();
        assert!(!app.ui.auto_mix_pending());
    }

    #[test]
    fn empty_locked_candidate_has_no_apply_or_undo_checkpoint() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = fixture(directory.path());
        let locked = mix_assistant::MixLocks {
            gain: true,
            eq: true,
            compression: true,
            pan: true,
        };
        for track in &mut app.ui.project.tracks {
            track.mix_locks = locked;
        }
        app.ui.project.master_mix_locks = locked;
        let before = serde_json::to_value(&app.ui.project).unwrap();
        app.request_auto_mix();
        await_auto_mix(&mut app);
        assert!(
            app.ui
                .auto_mix_preview()
                .unwrap()
                .candidates
                .iter()
                .all(|candidate| candidate.changes.is_empty())
        );
        app.request_auto_mix_apply(0);
        assert!(app.applied_mix.is_none());
        assert!(!app.ui.mix_applied());
        assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), before);
        keyboard_undo(&mut app);
        assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), before);
    }
}
