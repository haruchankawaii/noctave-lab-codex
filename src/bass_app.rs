//! Worker orchestration and transactional, instrument-backed bass audition.
use super::*;

impl App {
    fn bass_recording(&self) -> bool {
        self.pending_recording.is_some()
            || self.audio_recording_batch.is_some()
            || !self.takes.is_empty()
            || self
                .engine
                .as_ref()
                .is_some_and(|engine| engine.status().recording)
    }

    fn bass_instrument(&self) -> Option<Uuid> {
        self.ui.project.bass_generation.target.filter(|id| {
            self.ui.project.find_track(*id).is_some_and(|track| {
                track.kind == TrackKind::Midi && track.has_pitched_instrument()
            })
        })
    }

    pub(super) fn generate_bass(&mut self) {
        if self.rhythm_jobs.pending()
            || self.bass_recording()
            || self.analysis_jobs.pending()
            || self.harmony_jobs.pending()
        {
            self.message =
                "Finish the take, pitch analysis or harmony generation before generating bass"
                    .into();
            return;
        }
        let settings = self.ui.project.bass_generation.clone();
        if let Err(error) = settings.validate() {
            self.ui.set_bass_result(Err(error));
            return;
        }
        let project = self.ui.project.clone();
        let (request, cancelled) = self.bass_jobs.start();
        self.stop_idea_preview(true);
        self.ui.set_bass_pending(true);
        let (tx, rx) = mpsc::channel();
        self.jobs.push(rx);
        std::thread::spawn(move || {
            let result = bass::generate_cancellable(&project, &settings, &cancelled).map(Box::new);
            let _ = tx.send(JobResult::Bass {
                request,
                project: project.id,
                result,
            });
        });
    }

    pub(super) fn cancel_bass(&mut self) {
        self.bass_jobs.cancel();
        self.ui.set_bass_result(Err(
            "Bass generation cancelled; previous alternatives are preserved".into(),
        ));
        self.message =
            "Bass generation cancelled; the arrangement and previous candidates are preserved"
                .into();
    }

    pub(super) fn finish_bass(
        &mut self,
        request: Uuid,
        project: Uuid,
        result: Result<Box<bass::BassPreview>, String>,
    ) -> bool {
        if !self.bass_jobs.finish(request) {
            return false;
        }
        if project != self.ui.project.id {
            self.ui.set_bass_pending(false);
            return false;
        }
        match result {
            Ok(preview)
                if preview.signature
                    == bass::input_signature(
                        &self.ui.project,
                        &self.ui.project.bass_generation,
                    ) =>
            {
                self.ui.set_bass_result(Ok(*preview));
                true
            }
            Ok(_) => {
                self.ui.set_bass_result(Err("Harmony, bass controls, section context or locked passages changed. Generate again to review current alternatives.".into()));
                false
            }
            Err(error) => {
                self.ui.set_bass_result(Err(error));
                false
            }
        }
    }

    pub(super) fn apply_bass(&mut self, index: usize) {
        if self.rhythm_jobs.pending()
            || self.bass_recording()
            || self.bass_jobs.pending()
            || self.analysis_jobs.pending()
            || self.harmony_jobs.pending()
        {
            self.message = "Finish the take or active generation before applying bass".into();
            return;
        }
        let Some(preview) = self.ui.bass_preview().cloned() else {
            return;
        };
        if preview.signature
            != bass::input_signature(&self.ui.project, &self.ui.project.bass_generation)
        {
            self.ui.set_bass_result(Err(
                "Bass alternative is stale. Generate again before Apply.".into(),
            ));
            return;
        }
        match bass::apply_candidate(&self.ui.project, &preview, index, self.bass_instrument()) {
            Ok((project, track)) => {
                self.stop_idea_preview(true);
                self.ui.checkpoint();
                self.ui.project = project;
                self.ui.project_changed();
                self.sync_needed = true;
                if let Some(clip) = self
                    .ui
                    .project
                    .find_track(track)
                    .and_then(|track| track.clips.first())
                    .map(|clip| clip.id)
                {
                    self.ui.select_clip(clip);
                } else {
                    self.ui.selected_track = Some(track);
                }
                self.message = "Applied a new editable bass MIDI alternative as one Undo; source audio, old MIDI and locked passages are preserved.".into();
            }
            Err(error) => self.message = error,
        }
    }

    pub(super) fn preview_bass(&mut self, index: usize) {
        if self.rhythm_jobs.pending()
            || self.bass_recording()
            || self.bass_jobs.pending()
            || self.analysis_jobs.pending()
            || self.harmony_jobs.pending()
        {
            self.message = "Finish the take or active generation before previewing bass".into();
            return;
        }
        let Some(preview) = self.ui.bass_preview().cloned() else {
            return;
        };
        if preview.signature
            != bass::input_signature(&self.ui.project, &self.ui.project.bass_generation)
        {
            self.message = "Bass alternative is stale. Generate again before previewing.".into();
            return;
        }
        let project = match bass::preview_project(
            &self.ui.project,
            &preview,
            index,
            self.bass_instrument(),
        ) {
            Ok(project) => project,
            Err(error) => {
                self.message = error;
                return;
            }
        };
        // Keep the first audition's transport checkpoint across candidate swaps.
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
            self.message = "Open Audio settings to hear the bass alternative".into();
            return;
        };
        let request = Uuid::new_v4();
        match engine.preview(
            request,
            &project,
            &self.directory,
            preview.settings.start_beat,
            preview.settings.start_beat + preview.settings.length_beats,
        ) {
            Ok(()) => {
                self.idea_preview = Some(IdeaPreviewSession {
                    request,
                    source: self.ui.project.id,
                    mode: IdeaPreviewMode::Interpreted,
                    position,
                    playing,
                    harmony: false,
                    bass: true,
                    rhythm: false,
                    mix: false,
                    auto_mix: false,
                    master: false,
                });
                self.ui.set_bass_previewing(true);
                self.sync_needed = false;
                self.message = "Auditioning bass through the chosen instrument; arrangement and playback checkpoint are preserved".into();
            }
            Err(error) => {
                engine.seek(position);
                if playing {
                    engine.play();
                }
                self.message = error;
            }
        }
    }

    pub(super) fn stop_bass_preview(&mut self) {
        if self.idea_preview.is_some_and(|preview| preview.bass) {
            self.stop_idea_preview(true);
        }
        self.ui.set_bass_previewing(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(directory: &Path) -> App {
        let mut app = crate::tests::offline_app(directory);
        app.ui.project.harmony = vec![model::HarmonyEvent {
            id: Uuid::new_v4(),
            name: "Em7".into(),
            start_beat: 0.0,
            length_beats: 16.0,
            locked: false,
            chord: None,
        }];
        app
    }
    fn await_bass(app: &mut App) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while app.bass_jobs.pending() {
            assert!(
                Instant::now() < deadline,
                "Bass worker did not finish: {}",
                app.message
            );
            app.events();
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    fn undo(app: &mut App) {
        let ctx = egui::Context::default();
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280.0, 720.0),
                )),
                modifiers: egui::Modifiers::CTRL,
                events: vec![egui::Event::Key {
                    key: egui::Key::Z,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::CTRL,
                }],
                ..Default::default()
            },
            |ctx| {
                app.ui.show(ctx, &AudioView::default());
            },
        );
    }

    #[test]
    fn real_worker_is_transient_and_apply_preserves_sources_as_one_undo() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = fixture(directory.path());
        let source = app.ui.project.add_track(TrackKind::Midi);
        app.ui.project.find_track_mut(source).unwrap().plugin = Some(model::PluginRef {
            path: "bass.vst3".into(),
            class_id: strings::NOCTAVE_BASS_CLASS.into(),
            name: "Bass".into(),
            state: vec![2, 4, 8],
            parameters: Default::default(),
        });
        let mut clip = Clip::midi(
            "Locked bass",
            0.0,
            2.0,
            vec![Note {
                pitch: 28,
                start_beat: 0.5,
                length_beats: 0.5,
                velocity: 0.81,
                string_position: None,
            }],
        );
        clip.locked = true;
        app.ui
            .project
            .find_track_mut(source)
            .unwrap()
            .clips
            .push(clip);
        app.ui.project.bass_generation.target = Some(source);
        let before = serde_json::to_value(&app.ui.project).unwrap();
        app.playback_start = 13.0;
        app.perform(UiAction::GenerateBass);
        await_bass(&mut app);
        assert_eq!(app.ui.bass_preview().unwrap().candidates.len(), 3);
        assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), before);
        assert!(!app.ui.dirty);
        app.perform(UiAction::ApplyBass { candidate: 1 });
        assert_eq!(app.ui.project.tracks.len(), 2);
        assert_eq!(
            serde_json::to_value(&app.ui.project.tracks[0]).unwrap(),
            before["tracks"][0]
        );
        assert_eq!(
            serde_json::to_value(&app.ui.project.harmony).unwrap(),
            before["harmony"]
        );
        assert_eq!(
            app.ui.project.tracks[1].plugin.as_ref().unwrap().state,
            vec![2, 4, 8]
        );
        assert!(
            app.ui.project.tracks[1]
                .clips
                .iter()
                .any(|clip| clip.locked)
        );
        assert_eq!(app.playback_start, 13.0);
        app.ui.project.validate().unwrap();
        undo(&mut app);
        assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), before);
    }

    #[test]
    fn replaced_cancelled_or_stale_completions_cannot_publish_candidates() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = fixture(directory.path());
        let preview = bass::generate(&app.ui.project, &app.ui.project.bass_generation).unwrap();
        let (old, old_cancel) = app.bass_jobs.start();
        let (current, _) = app.bass_jobs.start();
        assert!(old_cancel.load(Ordering::Relaxed));
        assert!(!app.finish_bass(old, app.ui.project.id, Ok(Box::new(preview.clone()))));
        assert!(app.bass_jobs.pending());
        app.ui.project.bass_generation.seed += 1;
        let before = serde_json::to_value(&app.ui.project).unwrap();
        assert!(!app.finish_bass(current, app.ui.project.id, Ok(Box::new(preview.clone()))));
        assert!(app.ui.bass_preview().is_none());
        assert!(!app.bass_jobs.pending());
        let (cancelled, flag) = app.bass_jobs.start();
        app.cancel_bass();
        assert!(flag.load(Ordering::Relaxed));
        assert!(!app.finish_bass(cancelled, app.ui.project.id, Ok(Box::new(preview))));
        assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), before);
        assert!(!app.ui.dirty);
    }

    #[test]
    fn changed_chords_disable_application_and_missing_instrument_blocks_audition() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = fixture(directory.path());
        let preview = bass::generate(&app.ui.project, &app.ui.project.bass_generation).unwrap();
        app.ui.set_bass_result(Ok(preview));
        let before = serde_json::to_value(&app.ui.project).unwrap();
        app.perform(UiAction::PreviewBass { candidate: 0 });
        assert!(app.message.contains("VST3"));
        assert!(app.idea_preview.is_none());
        assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), before);
        app.ui.project.harmony[0].name = "Am7".into();
        let changed = serde_json::to_value(&app.ui.project).unwrap();
        app.perform(UiAction::ApplyBass { candidate: 0 });
        assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), changed);
        assert_eq!(app.ui.project.tracks.len(), 0);
        assert!(!app.ui.dirty);
    }

    #[test]
    fn recording_and_other_composition_jobs_block_bass_generation_and_apply() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = fixture(directory.path());
        let preview = bass::generate(&app.ui.project, &app.ui.project.bass_generation).unwrap();
        app.ui.set_bass_result(Ok(preview));
        app.harmony_jobs.start();
        app.generate_bass();
        assert!(!app.bass_jobs.pending());
        app.harmony_jobs.cancel();
        app.analysis_jobs.start();
        app.generate_bass();
        assert!(!app.bass_jobs.pending());
        app.analysis_jobs.cancel();
        let track = app.ui.project.add_track(TrackKind::Midi);
        app.takes.insert(
            track,
            MidiTake {
                track,
                start: 0.0,
                notes: vec![],
                controls: vec![],
                active: Default::default(),
                positions: Default::default(),
                started_at: Instant::now(),
                original_cache: None,
            },
        );
        let before = serde_json::to_value(&app.ui.project).unwrap();
        app.generate_bass();
        assert!(!app.bass_jobs.pending());
        app.apply_bass(0);
        assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), before);
    }

    #[test]
    fn stopping_bass_does_not_interrupt_an_unrelated_idea_preview() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = fixture(directory.path());
        let request = Uuid::new_v4();
        app.idea_preview = Some(IdeaPreviewSession {
            request,
            source: app.ui.project.id,
            mode: IdeaPreviewMode::Interpreted,
            position: 7.0,
            playing: false,
            harmony: false,
            bass: false,
            rhythm: false,
            mix: false,
            auto_mix: false,
            master: false,
        });
        app.stop_bass_preview();
        assert_eq!(app.idea_preview.unwrap().request, request);
        app.idea_preview.as_mut().unwrap().bass = true;
        app.stop_bass_preview();
        assert!(app.idea_preview.is_none());
    }
}
