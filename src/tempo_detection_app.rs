use super::*;
use noctave_lab::{
    reference_audition::SampleAudition,
    tempo_detection::{TempoAnalysis, TempoGrid, TempoSource},
    ui::{TempoDetectDialog, TempoDetectPhase},
};

impl App {
    pub(super) fn detect_clip_tempo(&mut self, clip: Uuid) {
        if self.composition_recording() || self.closing {
            self.message = "Finish the take before opening tempo detection.".into();
            return;
        }
        let source = match TempoSource::from_clip(&self.ui.project, clip) {
            Ok(source) => source,
            Err(error) => {
                self.message = error;
                return;
            }
        };
        self.close_tempo_detector();
        let (request, cancelled) = self.tempo_detection_jobs.start();
        self.ui.tempo_detect_dialog = Some(TempoDetectDialog {
            source: source.clone(),
            analysis: None,
            grid: TempoGrid {
                bpm: self.ui.project.bpm,
                downbeat_seconds: 0.0,
                bar: None,
                set_project_tempo: self.ui.project.tempo_map.is_empty(),
            },
            phase: TempoDetectPhase::Analyzing,
            message: String::new(),
            tempo_map: self.ui.project.tempo_map.clone(),
        });
        let directory = self.directory.clone();
        let (tx, rx) = mpsc::channel();
        self.jobs.push(rx);
        std::thread::spawn(move || {
            let result = source.analyze(&directory, &cancelled);
            let _ = tx.send(JobResult::TempoDetected { request, result });
        });
    }

    pub(super) fn finish_tempo_detection(
        &mut self,
        request: Uuid,
        result: Result<TempoAnalysis, String>,
    ) {
        if !self.tempo_detection_jobs.finish(request) {
            return;
        }
        let Some(draft) = self.ui.tempo_detect_dialog.as_mut() else {
            return;
        };
        draft.phase = TempoDetectPhase::Ready;
        if !draft.source.matches(&self.ui.project) {
            return;
        }
        match result {
            Ok(analysis) => {
                if let Some(candidate) = analysis.candidates.first() {
                    draft.grid.bpm = candidate.bpm;
                    draft.grid.downbeat_seconds = candidate.downbeat_seconds;
                } else {
                    draft.grid.downbeat_seconds = analysis.first_attack_seconds;
                }
                draft.analysis = Some(analysis);
            }
            Err(error) => draft.message = error,
        }
    }

    pub(super) fn preview_detected_tempo(&mut self) {
        let Some(draft) = self.ui.tempo_detect_dialog.as_mut() else {
            return;
        };
        if draft.phase != TempoDetectPhase::Ready
            || draft.analysis.is_none()
            || !draft.source.matches(&self.ui.project)
        {
            return;
        }
        let Some(rate) = self
            .engine
            .as_ref()
            .map(|engine| engine.settings.sample_rate)
        else {
            draft.message = "Open Audio Settings to hear the metronome preview.".into();
            return;
        };
        let (source, grid) = (draft.source.clone(), draft.grid);
        if self.mix_busy() || self.mix_jobs.pending() || self.loopback_request.is_some() {
            self.ui.tempo_detect_dialog.as_mut().unwrap().message =
                "Finish recording or the active audio job before previewing.".into();
            return;
        }
        if self.sync_needed {
            self.sync();
        }
        let (request, cancelled) = self.tempo_detection_jobs.start();
        let draft = self.ui.tempo_detect_dialog.as_mut().unwrap();
        draft.phase = TempoDetectPhase::PreparingPreview;
        draft.message.clear();
        let directory = self.directory.clone();
        let (tx, rx) = mpsc::channel();
        self.jobs.push(rx);
        std::thread::spawn(move || {
            let result = source.preview(&directory, grid, rate, &cancelled);
            let _ = tx.send(JobResult::TempoPreviewReady { request, result });
        });
    }

    pub(super) fn finish_tempo_preview(
        &mut self,
        request: Uuid,
        result: Result<SampleAudition, String>,
    ) {
        if !self.tempo_detection_jobs.finish(request) {
            return;
        }
        let busy = self.mix_busy() || self.mix_jobs.pending() || self.loopback_request.is_some();
        let Some(draft) = self.ui.tempo_detect_dialog.as_mut() else {
            return;
        };
        draft.phase = TempoDetectPhase::Ready;
        if busy || !draft.source.matches(&self.ui.project) {
            return;
        }
        let playback = match result {
            Ok(playback) => playback,
            Err(error) => {
                draft.message = error;
                return;
            }
        };
        let clip = draft.source.clip;
        let Some(engine) = &self.engine else {
            draft.message = "Open Audio Settings to hear the metronome preview.".into();
            return;
        };
        let status = engine.status();
        let (position, playing) = self
            .idea_preview
            .map_or((status.position_beats, status.playing), |previous| {
                (previous.position, previous.playing)
            });
        self.stop_idea_preview(false);
        self.reset_live_notes();
        let engine = self.engine.as_ref().unwrap();
        engine.pause();
        match engine.preview_samples(request, playback) {
            Ok(()) => {
                self.idea_preview = Some(IdeaPreviewSession {
                    request,
                    source: clip,
                    mode: IdeaPreviewMode::Raw,
                    position,
                    playing,
                    harmony: false,
                    bass: false,
                    rhythm: false,
                    mix: false,
                    auto_mix: false,
                    master: false,
                });
                self.ui.tempo_detect_dialog.as_mut().unwrap().phase = TempoDetectPhase::Previewing;
            }
            Err(error) => {
                engine.seek(position);
                if playing {
                    engine.play();
                }
                self.ui.tempo_detect_dialog.as_mut().unwrap().message = error;
            }
        }
    }

    pub(super) fn clear_tempo_preview_state(&mut self) {
        let Some(draft) = self.ui.tempo_detect_dialog.as_mut() else {
            return;
        };
        if draft.phase == TempoDetectPhase::PreparingPreview {
            self.tempo_detection_jobs.cancel();
        }
        if matches!(
            draft.phase,
            TempoDetectPhase::PreparingPreview | TempoDetectPhase::Previewing
        ) {
            draft.phase = TempoDetectPhase::Ready;
        }
    }

    pub(super) fn stop_tempo_preview(&mut self) {
        match self
            .ui
            .tempo_detect_dialog
            .as_ref()
            .map(|draft| draft.phase)
        {
            Some(TempoDetectPhase::Previewing) => {
                self.stop_idea_preview(true);
            }
            Some(TempoDetectPhase::PreparingPreview) => self.clear_tempo_preview_state(),
            _ => {}
        }
    }

    pub(super) fn close_tempo_detector(&mut self) {
        self.stop_tempo_preview();
        self.tempo_detection_jobs.cancel();
        self.ui.tempo_detect_dialog = None;
    }

    pub(super) fn apply_detected_tempo(&mut self) {
        let busy = self.mix_busy() || self.mix_jobs.pending();
        let Some(draft) = self.ui.tempo_detect_dialog.as_mut() else {
            return;
        };
        if busy || draft.analysis.is_none() {
            draft.message =
                "Finish recording or the active audio job before applying the grid.".into();
            return;
        }
        let project = &self.ui.project;
        let grid = draft.grid;
        if grid.set_project_tempo
            && !project.tempo_map.is_empty()
            && draft.tempo_map != project.tempo_map
        {
            draft.grid.set_project_tempo = false;
            draft.message =
                "Tempo automation changed. Review the tempo option before applying.".into();
            return;
        }
        let clip = draft.source.clip;
        let result = draft
            .source
            .placement(project, grid)
            .and_then(|(bar, start)| {
                draft
                    .source
                    .apply(project, grid)
                    .map(|candidate| (bar, start, candidate))
            });
        match result {
            Ok((bar, start, candidate)) => {
                let unchanged = candidate.bpm == project.bpm
                    && candidate.tempo_map == project.tempo_map
                    && project
                        .find_clip(clip)
                        .is_some_and(|clip| (clip.start_beat - start).abs() < 1e-7);
                self.close_tempo_detector();
                if !unchanged {
                    self.ui.checkpoint();
                    self.ui.project = candidate;
                    self.ui.select_clip(clip);
                    self.ui.project_changed();
                    self.cache_activity();
                    self.sync_needed = true;
                }
                self.message = if grid.set_project_tempo {
                    format!("{:.1} BPM · Clip downbeat at bar {bar}", grid.bpm)
                } else {
                    format!("Clip downbeat at bar {bar}")
                };
                self.ui.status_toast = self.message.clone();
            }
            Err(error) => draft.message = error,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use noctave_lab::tempo::{TempoCurve, TempoPoint};

    #[test]
    fn detection_and_unavailable_preview_leave_the_project_intact_then_apply_undoes_once() {
        let temp = tempfile::tempdir().unwrap();
        let directory = temp.path();
        let path = directory.join("pulse.wav");
        let mut writer = hound::WavWriter::create(
            &path,
            hound::WavSpec {
                channels: 1,
                sample_rate: 8_000,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )
        .unwrap();
        for frame in 0..24_000 {
            let decay = frame % 4_000;
            let sample = if decay < 250 && decay % 8 < 4 {
                3_000_i16
            } else {
                0
            };
            writer.write_sample(sample).unwrap();
        }
        writer.finalize().unwrap();
        let mut app = crate::tests::offline_app(directory);
        let track = app.ui.project.add_track(TrackKind::Audio);
        let clip = app
            .ui
            .project
            .import_audio(&path, track, 0.0, directory)
            .unwrap();
        app.ui
            .project
            .set_tempo_map(vec![TempoPoint::new(12.0, 95.0, TempoCurve::Step)])
            .unwrap();
        let before = serde_json::to_vec(&app.ui.project).unwrap();
        app.perform(UiAction::DetectTempo { clip });
        let deadline = Instant::now() + Duration::from_secs(4);
        while app.tempo_detection_jobs.pending() && Instant::now() < deadline {
            app.events();
            std::thread::sleep(Duration::from_millis(2));
        }
        let draft = app.ui.tempo_detect_dialog.as_ref().unwrap();
        assert_eq!(draft.phase, TempoDetectPhase::Ready);
        assert!(draft.analysis.is_some());
        assert!(!draft.grid.set_project_tempo);
        assert_eq!(serde_json::to_vec(&app.ui.project).unwrap(), before);

        app.perform(UiAction::PreviewDetectedTempo);
        let draft = app.ui.tempo_detect_dialog.as_mut().unwrap();
        assert!(draft.message.contains("Audio Settings"));
        draft.grid = TempoGrid {
            bpm: 135.0,
            downbeat_seconds: 0.24,
            bar: Some(2),
            set_project_tempo: true,
        };
        app.perform(UiAction::ApplyDetectedTempo);
        assert!(app.ui.tempo_detect_dialog.is_none());
        assert_eq!(app.ui.project.bpm, 135.0);
        assert!(app.ui.project.tempo_map.is_empty());
        let moved = app.ui.project.find_clip(clip).unwrap();
        assert!((app.ui.project.seconds_between(moved.start_beat, 4.0) - 0.24).abs() < 1e-8);
        assert!(app.ui.undo());
        assert_eq!(serde_json::to_vec(&app.ui.project).unwrap(), before);
        assert!(!app.ui.can_undo());
    }
}
