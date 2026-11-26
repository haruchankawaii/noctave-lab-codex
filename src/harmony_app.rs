//! Worker orchestration and transactional composition previews.
use super::*;

pub(super) struct StackAnalysisItem {
    pub track: Uuid,
    pub source: Uuid,
    pub signature: String,
    pub result: Result<analysis::AnalysisResult, String>,
}

pub(super) fn analyze_source_window(
    project: &Project,
    source: &Clip,
    role: &str,
    directory: &Path,
    cancelled: &AtomicBool,
) -> Result<analysis::AnalysisResult, String> {
    if cancelled.load(Ordering::Relaxed) {
        return Err("Pitch analysis cancelled".into());
    }
    let ClipContent::Audio { path, .. } = &source.content else {
        return Err("Expected an audio source".into());
    };
    let path = if Path::new(path).is_absolute() {
        PathBuf::from(path)
    } else {
        directory.join(path)
    };
    let mut wave = model::load_wave(path)?;
    if cancelled.load(Ordering::Relaxed) {
        return Err("Pitch analysis cancelled".into());
    }
    let bpm = project.bpm;
    let timing = project.tempo_timeline();
    let first =
        (source.source_offset_beats * 60.0 / bpm * wave.sample_rate as f64).floor() as usize;
    let count = (timing.seconds_between(source.start_beat, source.end_beat())
        * wave.sample_rate as f64)
        .ceil() as usize;
    if first >= wave.samples.len() {
        return Err("Clip source offset is beyond the recording".into());
    }
    wave.samples =
        wave.samples[first..first.saturating_add(count).min(wave.samples.len())].to_vec();
    let mut result = analysis::analyze_reference_with_cancel(&wave, bpm, role, cancelled)?;
    for note in &mut result.notes {
        let start = timing.advance_beats(source.start_beat, note.start_beat * 60.0 / bpm);
        let end = timing.advance_beats(
            source.start_beat,
            (note.start_beat + note.length_beats) * 60.0 / bpm,
        );
        note.start_beat = start - source.start_beat;
        note.length_beats = end - start;
    }
    for phrase in &mut result.phrases {
        phrase.start_beat = (timing
            .advance_beats(source.start_beat, phrase.start_beat * 60.0 / bpm)
            - source.start_beat)
            .clamp(0.0, source.length_beats);
        phrase.end_beat = (timing.advance_beats(source.start_beat, phrase.end_beat * 60.0 / bpm)
            - source.start_beat)
            .clamp(0.0, source.length_beats);
    }
    result
        .phrases
        .retain(|phrase| phrase.end_beat > phrase.start_beat);
    let mut notes = Vec::new();
    let mut observations = Vec::new();
    for (mut note, observation) in result.notes.into_iter().zip(result.observations) {
        let end = (note.start_beat + note.length_beats).min(source.length_beats);
        note.start_beat = note.start_beat.clamp(0.0, source.length_beats);
        note.length_beats = end - note.start_beat;
        if note.length_beats > 0.0 {
            notes.push(note);
            observations.push(observation);
        }
    }
    result.notes = notes;
    result.observations = observations;
    Ok(result)
}

pub(super) fn prepare_idea_analysis(
    project: &Project,
    track: Uuid,
    source: Uuid,
    signature: String,
    result: analysis::AnalysisResult,
) -> Result<ideas::RawIdea, String> {
    let owner = idea_owner(project, source)
        .filter(|owner| owner.id == track)
        .ok_or("Idea source no longer exists on this layer")?;
    let clip = project
        .find_clip(source)
        .ok_or("Idea source no longer exists")?;
    let role = owner.role.clone().unwrap_or_else(|| "melody".into());
    if ideas::source_signature(project, clip, &role) != signature {
        return Err("Source changed during analysis; analyze the layer again".into());
    }
    let old = project.raw_idea(source);
    let mut candidate = old.cloned().unwrap_or_else(|| ideas::RawIdea::new(source));
    if candidate.settings.locked {
        return Err("Idea locked during analysis; previous interpretation preserved".into());
    }
    let previous = old
        .and_then(|idea| idea.analysis.as_ref())
        .map(|analysis| analysis.notes.as_slice());
    let interpreted = ideas::interpret_notes(
        &result.notes,
        previous.or(Some(result.notes.as_slice())),
        &role,
        &candidate.settings,
        clip.length_beats,
    )?;
    let mut warnings = result.warnings;
    for warning in interpreted.warnings {
        if !warnings.contains(&warning) {
            warnings.push(warning);
        }
    }
    candidate.analysis = Some(IdeaAnalysis {
        signature,
        detector_version: ideas::DETECTOR_VERSION,
        source_length_beats: clip.length_beats,
        role,
        raw_notes: result.notes,
        notes: interpreted.notes,
        observations: result.observations,
        phrases: result.phrases,
        confidence: result.confidence,
        warnings,
    });
    candidate.validate()?;
    Ok(candidate)
}

impl App {
    pub(super) fn composition_recording(&self) -> bool {
        self.pending_recording.is_some()
            || self.audio_recording_batch.is_some()
            || !self.takes.is_empty()
            || self
                .engine
                .as_ref()
                .is_some_and(|engine| engine.status().recording)
    }

    pub(super) fn analyze_idea_stack(&mut self) {
        if self.rhythm_jobs.pending()
            || self.composition_recording()
            || self.analysis_jobs.pending()
            || self.harmony_jobs.pending()
        {
            self.message =
                "Finish recording or the active analysis before analysing the stack".into();
            return;
        }
        let project = self.ui.project.clone();
        let settings = &project.harmony_generation;
        let (start, length) = settings
            .section
            .and_then(|id| project.sections.iter().find(|section| section.id == id))
            .map_or((settings.start_beat, settings.length_beats), |section| {
                (section.start_beat, section.length_beats)
            });
        let end = start + length;
        let mut sources = Vec::new();
        for track in &project.tracks {
            let role = track.role.as_deref().unwrap_or("Melody");
            if track.kind != TrackKind::Idea || !ideas::IdeaRole::classify(role).supports_pitch() {
                continue;
            }
            for source in &track.clips {
                if source.start_beat >= end
                    || source.end_beat() <= start
                    || (!settings.source_ids.is_empty()
                        && !settings.source_ids.contains(&source.id))
                {
                    continue;
                }
                if !matches!(source.content, ClipContent::Audio { .. })
                    || valid_idea_analysis(&project, source.id).is_some()
                    || project
                        .raw_idea(source.id)
                        .is_some_and(|idea| idea.settings.locked)
                {
                    continue;
                }
                sources.push((track.id, source.clone(), role.to_owned()));
            }
        }
        if sources.is_empty() {
            self.message = "Current pitched takes already have evidence. Unlock stale takes to analyse them; drum layers need rhythm analysis.".into();
            return;
        }
        if sources.len() > 256 {
            self.message = "Analyse fewer than 257 source takes at once".into();
            return;
        }
        let directory = self.directory.clone();
        let (request, cancelled) = self.analysis_jobs.start();
        let (tx, rx) = mpsc::channel();
        self.jobs.push(rx);
        self.message = format!(
            "Analysing {} pitched source takes on a worker…",
            sources.len()
        );
        std::thread::spawn(move || {
            let result = (|| {
                let mut output = Vec::new();
                for (track, source, role) in sources {
                    if cancelled.load(Ordering::Relaxed) {
                        return Err("Stack analysis cancelled; previous evidence preserved".into());
                    }
                    let signature = ideas::source_signature(&project, &source, &role);
                    let result =
                        analyze_source_window(&project, &source, &role, &directory, &cancelled);
                    output.push(StackAnalysisItem {
                        track,
                        source: source.id,
                        signature,
                        result,
                    });
                }
                if cancelled.load(Ordering::Relaxed) {
                    return Err("Stack analysis cancelled; previous evidence preserved".into());
                }
                Ok(output)
            })();
            let _ = tx.send(JobResult::AnalysisStack {
                request,
                project: project.id,
                result,
            });
        });
    }

    pub(super) fn finish_stack_analysis(
        &mut self,
        request: Uuid,
        project: Uuid,
        result: Result<Vec<StackAnalysisItem>, String>,
    ) -> bool {
        if !self.analysis_jobs.finish(request) {
            return false;
        }
        if project != self.ui.project.id {
            return false;
        }
        let records = match result {
            Ok(records) => records,
            Err(error) => {
                self.message = error;
                return false;
            }
        };
        let mut next = self.ui.project.clone();
        let mut errors = Vec::new();
        let mut changed = 0;
        for record in records {
            let result = record.result.and_then(|result| {
                prepare_idea_analysis(
                    &self.ui.project,
                    record.track,
                    record.source,
                    record.signature,
                    result,
                )
            });
            match result {
                Ok(idea) if self.ui.project.raw_idea(idea.source) != Some(&idea) => {
                    let source = idea.source;
                    *next.ensure_raw_idea(source) = idea;
                    changed += 1;
                }
                Ok(_) => {}
                Err(error) => errors.push(error),
            }
        }
        if changed > 0 {
            if let Err(error) = next.validate() {
                self.message = error;
                return false;
            }
            self.stop_idea_preview(true);
            self.ui.checkpoint();
            self.ui.project = next;
            self.ui.project_changed();
            self.sync_needed = true;
        }
        self.message = format!("Updated {changed} takes as one Undo. {}", errors.join("; "));
        changed > 0
    }

    pub(super) fn generate_harmony(&mut self) {
        if self.ui.accompaniment_pending()
            || self.rhythm_jobs.pending()
            || self.composition_recording()
            || self.analysis_jobs.pending()
        {
            self.message = "Finish the take, accompaniment or pitch analysis before generating harmony".into();
            return;
        }
        let settings = self.ui.project.harmony_generation.clone();
        if let Err(error) = settings.validate() {
            self.ui.set_harmony_result(Err(error));
            return;
        }
        let project = self.ui.project.clone();
        let (request, cancelled) = self.harmony_jobs.start();
        self.stop_idea_preview(true);
        self.ui.set_harmony_pending(true);
        let (tx, rx) = mpsc::channel();
        self.jobs.push(rx);
        std::thread::spawn(move || {
            let result =
                harmony::generate_cancellable(&project, &settings, &cancelled).map(Box::new);
            let _ = tx.send(JobResult::Harmony {
                request,
                project: project.id,
                result,
            });
        });
    }

    pub(super) fn finish_harmony(
        &mut self,
        request: Uuid,
        project: Uuid,
        result: Result<Box<harmony::HarmonyPreview>, String>,
    ) -> bool {
        if !self.harmony_jobs.finish(request) {
            return false;
        }
        if project != self.ui.project.id {
            self.ui.set_harmony_pending(false);
            return false;
        }
        match result {
            Ok(preview)
                if preview.signature
                    == harmony::input_signature(
                        &self.ui.project,
                        &self.ui.project.harmony_generation,
                    ) =>
            {
                self.ui.set_harmony_result(Ok(*preview));
                true
            }
            Ok(_) => {
                self.ui.set_harmony_result(Err("The source, chords, range or generator controls changed. Generate again to review current candidates.".into()));
                false
            }
            Err(error) => {
                self.ui.set_harmony_result(Err(error));
                false
            }
        }
    }

    pub(super) fn apply_harmony(&mut self, index: usize) {
        if self.rhythm_jobs.pending() || self.composition_recording() || self.harmony_jobs.pending()
        {
            self.message = "Finish the take or generation before Apply".into();
            return;
        }
        let Some(preview) = self.ui.harmony_preview().cloned() else {
            return;
        };
        if preview.signature
            != harmony::input_signature(&self.ui.project, &self.ui.project.harmony_generation)
        {
            self.ui.set_harmony_result(Err(
                "Candidate is stale. Generate again before Apply.".into()
            ));
            return;
        }
        match harmony::apply_candidate(
            &self.ui.project,
            &preview,
            index,
            self.ui.harmony_audition_track(),
        ) {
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
                self.message = "Applied harmony and a new editable MIDI alternative as one Undo; source audio and previous MIDI are preserved.".into();
            }
            Err(error) => self.message = error,
        }
    }

    pub(super) fn preview_harmony(&mut self, index: usize) {
        if self.rhythm_jobs.pending() || self.composition_recording() || self.harmony_jobs.pending()
        {
            self.message = "Finish the take or generation before previewing".into();
            return;
        }
        let Some(preview) = self.ui.harmony_preview().cloned() else {
            return;
        };
        if preview.signature
            != harmony::input_signature(&self.ui.project, &self.ui.project.harmony_generation)
        {
            self.message = "Candidate is stale. Generate again before previewing.".into();
            return;
        }
        let project = match harmony::preview_project(
            &self.ui.project,
            &preview,
            index,
            self.ui.harmony_audition_track(),
        ) {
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
            self.message = "Open Audio settings to hear the candidate".into();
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
                    harmony: true,
                    bass: false,
                    rhythm: false,
                    mix: false,
                    auto_mix: false,
                    master: false,
                });
                self.ui.set_harmony_previewing(true);
                self.sync_needed = false;
                self.message = "Auditioning candidate chords; the arrangement and playback checkpoint are preserved".into();
            }
            Err(error) => self.message = error,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    fn await_analysis(app: &mut App, harmony: bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while if harmony {
            app.harmony_jobs.pending()
        } else {
            app.analysis_jobs.pending()
        } {
            assert!(
                Instant::now() < deadline,
                "Worker did not finish: {}",
                app.message
            );
            app.events();
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn stale_or_cancelled_harmony_completion_never_publishes_over_a_new_request() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = crate::tests::offline_app(directory.path());
        let preview =
            harmony::generate(&app.ui.project, &app.ui.project.harmony_generation).unwrap();
        let (old, old_cancel) = app.harmony_jobs.start();
        let (new, _) = app.harmony_jobs.start();
        assert!(old_cancel.load(Ordering::Relaxed));
        assert!(!app.finish_harmony(old, app.ui.project.id, Ok(Box::new(preview.clone()))));
        assert!(app.harmony_jobs.pending());
        app.ui.project.harmony_generation.seed += 1;
        let before = serde_json::to_value(&app.ui.project).unwrap();
        assert!(!app.finish_harmony(new, app.ui.project.id, Ok(Box::new(preview))));
        assert!(!app.harmony_jobs.pending());
        assert!(app.ui.harmony_preview().is_none());
        assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), before);
        assert!(!app.ui.dirty);
    }

    #[test]
    fn real_worker_generation_is_transient_and_apply_is_a_single_undo_transaction() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = crate::tests::offline_app(directory.path());
        let before = serde_json::to_value(&app.ui.project).unwrap();
        app.playback_start = 13.0;
        app.perform(UiAction::GenerateHarmony);
        await_analysis(&mut app, true);
        assert_eq!(app.ui.harmony_preview().unwrap().candidates.len(), 3);
        assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), before);
        assert!(!app.ui.dirty);
        app.perform(UiAction::ApplyHarmony { candidate: 0 });
        assert!(!app.ui.project.harmony.is_empty());
        assert!(
            app.ui
                .project
                .tracks
                .iter()
                .any(|track| track.clips.iter().any(
                    |clip| matches!(&clip.content, ClipContent::Midi { notes } if !notes.is_empty())
                ))
        );
        app.ui.project.validate().unwrap();
        assert_eq!(app.playback_start, 13.0);
        undo(&mut app);
        assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), before);
    }

    #[test]
    fn stack_worker_limits_sources_and_commits_evidence_without_modifying_wav() {
        let directory = tempfile::tempdir().unwrap();
        let source_path = directory.path().join("idea.wav");
        let mut writer = hound::WavWriter::create(
            &source_path,
            hound::WavSpec {
                channels: 1,
                sample_rate: 48_000,
                bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float,
            },
        )
        .unwrap();
        for index in 0..48_000 {
            writer
                .write_sample((std::f32::consts::TAU * 440.0 * index as f32 / 48_000.0).sin() * 0.2)
                .unwrap();
        }
        writer.finalize().unwrap();
        let bytes = std::fs::read(&source_path).unwrap();
        let mut app = crate::tests::offline_app(directory.path());
        let mut sources = Vec::new();
        for start in [0.0, 32.0] {
            let id = app.ui.project.add_track(TrackKind::Idea);
            let source = Uuid::new_v4();
            sources.push(source);
            let track = app.ui.project.find_track_mut(id).unwrap();
            track.role = Some("Melody".into());
            track.clips.push(Clip {
                id: source,
                name: "Pitch reference".into(),
                start_beat: start,
                length_beats: 2.0,
                source_offset_beats: 0.0,
                locked: false,
                source_clip: None,
                audio_edit: Default::default(),
                warp_source: None,
                midi_controls: Vec::new(),
                content: ClipContent::Audio {
                    path: source_path.to_string_lossy().into_owned(),
                    peaks: Vec::new(),
                    source_duration_seconds: 1.0,
                },
            });
        }
        app.ui.project.harmony_generation.length_beats = 8.0;
        app.ui.project.harmony_generation.source_ids = sources.clone();
        let before = serde_json::to_value(&app.ui.project).unwrap();
        app.perform(UiAction::AnalyzeIdeaStack);
        await_analysis(&mut app, false);
        assert!(
            app.ui
                .project
                .raw_idea(sources[0])
                .unwrap()
                .analysis
                .as_ref()
                .unwrap()
                .notes
                .iter()
                .any(|note| note.pitch == 69)
        );
        assert!(app.ui.project.raw_idea(sources[1]).is_none());
        assert_eq!(std::fs::read(&source_path).unwrap(), bytes);
        undo(&mut app);
        assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), before);
    }
}
