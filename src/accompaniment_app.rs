//! Shared-section accompaniment jobs and one-transaction native audition/apply.
use super::*;

impl App {
    pub(super) fn stop_accompaniment_before_live_audition(&mut self) {
        // Native accompaniment has a project identity and no assistant role;
        // other project auditions retain their existing live-input behavior.
        // Retire its request before a new sound can receive a late finish.
        if self.idea_preview.is_some_and(|preview| {
            preview.source == self.ui.project.id
                && !preview.harmony
                && !preview.bass
                && !preview.rhythm
                && !preview.mix
                && !preview.auto_mix
                && !preview.master
        }) {
            self.stop_idea_preview(true);
        }
    }

    fn accompaniment_busy(&self) -> bool {
        self.composition_recording()
            || self.pending_recording.is_some()
            || self.export_running
            || self.snapshot.is_some()
            || self.analysis_jobs.pending()
            || self.harmony_jobs.pending()
            || self.bass_jobs.pending()
            || self.rhythm_jobs.pending()
            || self.separation.view.status.busy()
            || self.transcription.view.status.busy()
    }

    pub(super) fn generate_accompaniment(
        &mut self,
        section: Option<Uuid>,
        include_counterpoint: bool,
    ) {
        if self.accompaniment_busy() {
            self.message =
                "Finish recording or the active operation before generating accompaniment".into();
            return;
        }
        let project = self.ui.project.clone();
        let settings = accompaniment::AccompanimentSettings {
            section,
            include_counterpoint,
        };
        self.stop_idea_preview(true);
        // All composition engines already share this gate. A request identity
        // prevents a cancelled harmony/accompaniment job from publishing late.
        let (request, cancelled) = self.harmony_jobs.start();
        self.ui.set_harmony_pending(true);
        self.ui.set_accompaniment_pending(true);
        let (tx, rx) = mpsc::channel();
        self.jobs.push(rx);
        std::thread::spawn(move || {
            let result =
                accompaniment::generate_cancellable(&project, &settings, &cancelled).map(Box::new);
            let _ = tx.send(JobResult::Accompaniment {
                request,
                project: project.id,
                result,
            });
        });
    }

    pub(super) fn cancel_accompaniment(&mut self) {
        self.harmony_jobs.cancel();
        self.ui.set_harmony_pending(false);
        self.ui.set_accompaniment_result(Err(
            "Accompaniment cancelled; the arrangement is preserved".into(),
        ));
    }

    pub(super) fn finish_accompaniment(
        &mut self,
        request: Uuid,
        project: Uuid,
        result: Result<Box<accompaniment::AccompanimentPreview>, String>,
    ) -> bool {
        if !self.harmony_jobs.finish(request) {
            return false;
        }
        self.ui.set_harmony_pending(false);
        if project != self.ui.project.id {
            self.ui.set_accompaniment_pending(false);
            return false;
        }
        match result {
            Ok(preview)
                if preview.signature
                    == accompaniment::input_signature(&self.ui.project, &preview.settings) =>
            {
                self.ui.set_accompaniment_result(Ok(*preview));
                true
            }
            Ok(_) => {
                self.ui.set_accompaniment_result(Err(
                    "Project changed during generation; generate again for the current arrangement"
                        .into(),
                ));
                false
            }
            Err(error) => {
                self.ui.set_accompaniment_result(Err(error));
                false
            }
        }
    }

    pub(super) fn apply_accompaniment(&mut self) {
        if self.accompaniment_busy() {
            self.message = "Finish the active operation before adding accompaniment".into();
            return;
        }
        let Some(preview) = self.ui.accompaniment_preview().cloned() else {
            return;
        };
        match accompaniment::apply_preview(&self.ui.project, &preview) {
            Ok(project) => {
                let track = preview.tracks.first().map(|track| track.id);
                self.stop_idea_preview(true);
                self.ui.checkpoint();
                self.ui.project = project;
                self.ui.project_changed();
                self.ui.selected_track = track;
                self.sync_needed = true;
                self.message =
                    "Added Harmony, Bass and starter Drums as one Undo; source parts are preserved"
                        .into();
            }
            Err(error) => self.message = error,
        }
    }

    pub(super) fn preview_accompaniment(&mut self) {
        if self.accompaniment_busy() {
            self.message = "Finish the active operation before auditioning accompaniment".into();
            return;
        }
        let Some(preview) = self.ui.accompaniment_preview().cloned() else {
            return;
        };
        let project = match accompaniment::preview_project(&self.ui.project, &preview) {
            Ok(project) => project,
            Err(error) => {
                self.message = error;
                return;
            }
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
            self.message = "Open Audio settings to hear accompaniment".into();
            return;
        };
        let request = Uuid::new_v4();
        engine.pause();
        match engine.preview_native(
            request,
            &project,
            &self.directory,
            preview.start_beat,
            preview.start_beat + preview.length_beats,
        ) {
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
                    master: false,
                });
                self.ui.set_accompaniment_previewing(true);
                self.sync_needed = false;
                self.message = "Auditioning native accompaniment; the arrangement and playback checkpoint are preserved".into();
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{offline_app, undo_project_for_test};

    fn fixture(app: &mut App) -> accompaniment::AccompanimentPreview {
        app.ui.project.sections.push(model::SongSection {
            id: Uuid::new_v4(),
            name: "Verse".into(),
            start_beat: 0.0,
            length_beats: 16.0,
            locked: false,
            design: song::SectionDesign::default(),
        });
        accompaniment::generate_cancellable(
            &app.ui.project,
            &accompaniment::AccompanimentSettings::default(),
            &AtomicBool::new(false),
        )
        .unwrap()
    }

    fn install_session(app: &mut App, source: Uuid) -> Uuid {
        let request = Uuid::new_v4();
        app.idea_preview = Some(IdeaPreviewSession {
            request,
            source,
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
        request
    }

    #[test]
    fn new_chord_and_live_note_actions_retire_accompaniment_before_its_late_finish() {
        let temp = tempfile::tempdir().unwrap();
        let mut app = offline_app(temp.path());
        let track = app.ui.project.add_track(TrackKind::Midi);
        let before = serde_json::to_vec(&app.ui.project).unwrap();
        for action in [
            UiAction::PreviewChordMap {
                chords: vec![vec![60, 64, 67]],
            },
            UiAction::NoteOn {
                track,
                note: 60,
                velocity: 0.7,
            },
        ] {
            let source = app.ui.project.id;
            let old_request = install_session(&mut app, source);
            app.perform(action);
            assert!(app.idea_preview.is_none());
            let next_request = install_session(&mut app, Uuid::new_v4());
            assert!(!app.finish_idea_preview(old_request));
            assert_eq!(app.idea_preview.unwrap().request, next_request);
        }
        assert_eq!(serde_json::to_vec(&app.ui.project).unwrap(), before);
    }

    #[test]
    fn incoming_midi_retires_native_accompaniment_but_keeps_existing_idea_preview_semantics() {
        let temp = tempfile::tempdir().unwrap();
        let mut app = offline_app(temp.path());
        let source = app.ui.project.id;
        let request = install_session(&mut app, source);
        app.route_midi_events(Vec::new());
        assert_eq!(app.idea_preview.unwrap().request, request);
        let events = || {
            vec![crate::tests::event(MidiMessage::PitchBend {
                channel: 0,
                value: 32,
            })]
        };
        app.route_midi_events(events());
        assert!(app.idea_preview.is_none());
        let idea_request = install_session(&mut app, Uuid::new_v4());
        app.route_midi_events(events());
        assert_eq!(app.idea_preview.unwrap().request, idea_request);
        for role in 0..6 {
            let source = app.ui.project.id;
            let project_request = install_session(&mut app, source);
            let preview = app.idea_preview.as_mut().unwrap();
            match role {
                0 => preview.harmony = true,
                1 => preview.bass = true,
                2 => preview.rhythm = true,
                3 => preview.mix = true,
                4 => preview.auto_mix = true,
                _ => preview.master = true,
            }
            app.route_midi_events(events());
            assert_eq!(app.idea_preview.unwrap().request, project_request);
        }
    }

    #[test]
    fn accompaniment_apply_is_one_undo_and_repeated_apply_is_stale() {
        let temp = tempfile::tempdir().unwrap();
        let mut app = offline_app(temp.path());
        let preview = fixture(&mut app);
        let before = serde_json::to_vec(&app.ui.project).unwrap();
        app.ui.set_accompaniment_result(Ok(preview));
        app.apply_accompaniment();
        assert_eq!(app.ui.project.tracks.len(), 3);
        let applied = serde_json::to_vec(&app.ui.project).unwrap();
        app.apply_accompaniment();
        assert_eq!(serde_json::to_vec(&app.ui.project).unwrap(), applied);
        undo_project_for_test(&mut app);
        assert_eq!(serde_json::to_vec(&app.ui.project).unwrap(), before);
    }

    #[test]
    fn cancelled_or_stale_accompaniment_cannot_publish_or_clear_new_job() {
        let temp = tempfile::tempdir().unwrap();
        let mut app = offline_app(temp.path());
        let preview = fixture(&mut app);
        let project = app.ui.project.id;
        let (old, cancelled) = app.harmony_jobs.start();
        let (new, _) = app.harmony_jobs.start();
        assert!(cancelled.load(Ordering::Relaxed));
        assert!(!app.finish_accompaniment(old, project, Ok(Box::new(preview.clone()))));
        assert!(app.harmony_jobs.pending());
        app.ui.project.sections[0].design.energy = 0.95;
        assert!(!app.finish_accompaniment(new, project, Ok(Box::new(preview))));
        assert!(app.ui.accompaniment_preview().is_none());
        assert!(!app.harmony_jobs.pending());
    }

    #[test]
    fn export_or_other_work_prevents_accompaniment_apply() {
        let temp = tempfile::tempdir().unwrap();
        let mut app = offline_app(temp.path());
        let preview = fixture(&mut app);
        let before = serde_json::to_vec(&app.ui.project).unwrap();
        app.ui.set_accompaniment_result(Ok(preview));
        app.export_running = true;
        app.apply_accompaniment();
        assert_eq!(serde_json::to_vec(&app.ui.project).unwrap(), before);
        app.export_running = false;
        app.harmony_jobs.start();
        app.apply_accompaniment();
        assert_eq!(serde_json::to_vec(&app.ui.project).unwrap(), before);
    }

    #[test]
    fn harmony_cannot_replace_an_active_accompaniment_request() {
        let temp = tempfile::tempdir().unwrap();
        let mut app = offline_app(temp.path());
        fixture(&mut app);
        let (request, _) = app.harmony_jobs.start();
        app.ui.set_accompaniment_pending(true);
        app.generate_harmony();
        assert_eq!(app.harmony_jobs.active.as_ref().unwrap().0, request);
        app.cancel_accompaniment();
        assert!(!app.ui.accompaniment_pending());
        assert!(!app.harmony_jobs.pending());
    }

    #[test]
    fn actual_accompaniment_worker_publishes_offline_and_applies_as_one_undo() {
        let temp = tempfile::tempdir().unwrap();
        let mut app = offline_app(temp.path());
        fixture(&mut app);
        let section = app.ui.project.sections[0].id;
        let before = serde_json::to_vec(&app.ui.project).unwrap();
        app.generate_accompaniment(Some(section), false);
        assert!(app.ui.accompaniment_pending());
        let deadline = Instant::now() + Duration::from_secs(5);
        while app.harmony_jobs.pending() {
            assert!(Instant::now() < deadline, "Accompaniment worker stalled");
            app.events();
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(!app.ui.accompaniment_pending());
        let preview = app.ui.accompaniment_preview().unwrap();
        assert_eq!(preview.settings.section, Some(section));
        assert!(preview.note_counts.iter().all(|count| *count > 0));
        assert_eq!(serde_json::to_vec(&app.ui.project).unwrap(), before);
        app.apply_accompaniment();
        assert_eq!(app.ui.project.tracks.len(), 3);
        undo_project_for_test(&mut app);
        assert_eq!(serde_json::to_vec(&app.ui.project).unwrap(), before);
    }
}
