//! Source verification, acoustic workers and transactional drum audition.
use super::*;
#[cfg(test)]
#[path = "rhythm_app_tests.rs"]
mod tests;

#[derive(Clone, Copy)]
pub(super) enum RhythmTask {
    Analyze,
    Calibrate(rhythm::DrumClass),
    Generate,
    Preview(usize),
    Apply(usize),
}
pub(super) enum RhythmOutcome {
    Analysis(Box<rhythm::RhythmAnalysis>),
    Calibration(rhythm::DrumTemplate),
    Generated(Box<rhythm::RhythmPreview>),
    VerifiedPreview(usize),
    VerifiedApply(usize),
}
#[derive(Clone, Copy)]
pub(super) struct RhythmPreviewCheckpoint {
    pub request: Uuid,
    pub position: f64,
    pub playing: bool,
}

fn merge_detected_analysis(
    project: &Project,
    source: &Clip,
    mut next: rhythm::RhythmAnalysis,
) -> Result<rhythm::RhythmAnalysis, String> {
    let Some(old) = project.raw_idea(source.id).and_then(|i| i.rhythm.as_ref()) else {
        return Ok(next);
    };
    let mut locks = old.locks.clone();
    for section in project.sections.iter().filter(|s| s.locked) {
        let start = (section.start_beat - source.start_beat).max(0.0);
        let end = (section.start_beat + section.length_beats - source.start_beat)
            .min(source.length_beats);
        if end > start {
            locks.push(rhythm::RhythmLock {
                class: None,
                start_beat: start,
                end_beat: end,
            });
        }
    }
    let protected =
        !old.corrections.is_empty() || !old.burst_corrections.is_empty() || !locks.is_empty();
    if !protected {
        return Ok(next);
    }
    if old.signature != next.signature
        || old.audio_fingerprint != next.audio_fingerprint
        || old.raw_hits.len() != next.raw_hits.len()
        || old.raw_bursts != next.raw_bursts
    {
        return Err("Source or detected grouping changed with saved corrections/locks. Reset interpreted edits, or explicitly unlock the protected section before detecting again. Raw evidence and WAV are preserved.".into());
    }
    next.corrections = old.corrections.clone();
    next.burst_corrections = old.burst_corrections.clone();
    next.locks = old.locks.clone();
    next.validate()?;
    let before = old.effective_hits()?;
    let after = next.effective_hits()?;
    for lock in locks {
        let pattern = |hits: &[rhythm::DrumHit]| {
            hits.iter()
                .filter(|h| {
                    h.start_beat >= lock.start_beat
                        && h.start_beat < lock.end_beat
                        && lock.class.is_none_or(|c| c == h.class)
                })
                .map(|h| (h.class, h.start_beat, h.velocity))
                .collect::<Vec<_>>()
        };
        if pattern(&before) != pattern(&after) {
            return Err("New calibration changes a protected drum lane or section. Unlock that region before replacing its interpretation.".into());
        }
    }
    Ok(next)
}

/// Decode only the selected source window. Bounds and cancellation apply before
/// allocating a recording-sized buffer; no source or device is modified.
pub(super) fn read_source_window(
    project: &Project,
    source: &Clip,
    directory: &Path,
    cancelled: &AtomicBool,
) -> Result<model::WaveData, String> {
    if cancelled.load(Ordering::Relaxed) {
        return Err("Rhythm source read cancelled".into());
    }
    let ClipContent::Audio { path, .. } = &source.content else {
        return Err("Rhythm Capture needs an audio Idea recording".into());
    };
    let path = Project::resolve_audio_path(path, directory);
    let original =
        std::fs::metadata(&path).map_err(|e| format!("Cannot read rhythm source: {e}"))?;
    let stamp = (original.len(), original.modified().ok());
    let mut reader = hound::WavReader::open(&path).map_err(|e| e.to_string())?;
    let spec = reader.spec();
    if ![1, 2].contains(&spec.channels) || !(8_000..=192_000).contains(&spec.sample_rate) {
        return Err("Rhythm Capture supports mono/stereo WAV at 8–192 kHz".into());
    }
    let seconds = project.seconds_between(source.start_beat, source.end_beat());
    if !seconds.is_finite() || seconds <= 0.0 || seconds > 120.0 {
        return Err(
            "Select or trim an Idea window of at most two minutes for Rhythm Capture".into(),
        );
    }
    let first = (source.source_offset_beats * 60.0 / project.bpm * f64::from(spec.sample_rate))
        .floor() as u64;
    let total = u64::from(reader.duration());
    if first >= total {
        return Err("Rhythm source offset is beyond the recording".into());
    }
    let frames = ((seconds * f64::from(spec.sample_rate)).ceil() as u64).min(total - first);
    if frames > 16_000_000 {
        return Err(
            "Select a shorter rhythm window at this sample rate (16 million frame limit)".into(),
        );
    }
    reader.seek(first as u32).map_err(|e| e.to_string())?;
    let mut wave = model::WaveData {
        samples: Vec::with_capacity(frames as usize),
        sample_rate: spec.sample_rate,
    };
    let mut read_samples = 0;
    let mut append = |sample: f32, index: usize| -> Result<(), String> {
        read_samples = index + 1;
        if index.is_multiple_of(4096) && cancelled.load(Ordering::Relaxed) {
            return Err("Rhythm source read cancelled".into());
        }
        if !sample.is_finite() {
            return Err(
                "Rhythm source contains nonfinite audio; previous evidence preserved".into(),
            );
        }
        if spec.channels == 1 {
            wave.samples.push([sample, sample]);
        } else if index.is_multiple_of(2) {
            wave.samples.push([sample, 0.0]);
        } else {
            wave.samples.last_mut().unwrap()[1] = sample;
        }
        Ok(())
    };
    let count = frames as usize * usize::from(spec.channels);
    match spec.sample_format {
        hound::SampleFormat::Float if spec.bits_per_sample == 32 => {
            for (i, sample) in reader.samples::<f32>().take(count).enumerate() {
                append(sample.map_err(|e| e.to_string())?, i)?;
            }
        }
        hound::SampleFormat::Int if [8, 16, 24, 32].contains(&spec.bits_per_sample) => {
            let scale = (1_u64 << (spec.bits_per_sample - 1)) as f32;
            for (i, sample) in reader.samples::<i32>().take(count).enumerate() {
                append(sample.map_err(|e| e.to_string())? as f32 / scale, i)?;
            }
        }
        _ => return Err("Unsupported rhythm WAV encoding".into()),
    }
    if read_samples != count || wave.samples.len() != frames as usize {
        return Err("Rhythm source WAV ended before the selected window".into());
    }
    let current = std::fs::metadata(&path).map_err(|e| e.to_string())?;
    if stamp != (current.len(), current.modified().ok()) {
        return Err("WAV changed during reading; retry analysis with the current recording".into());
    }
    if cancelled.load(Ordering::Relaxed) {
        return Err("Rhythm source read cancelled".into());
    }
    Ok(wave)
}

impl App {
    pub(super) fn reset_rhythm_edits(&mut self) {
        let Some(source) = self
            .ui
            .project
            .rhythm_settings
            .source
            .and_then(|id| self.ui.project.find_clip(id))
            .cloned()
        else {
            return;
        };
        let locked = source.locked
            || self.composition_recording()
            || self.rhythm_jobs.pending()
            || self
                .ui
                .project
                .raw_idea(source.id)
                .is_some_and(|i| i.settings.locked || i.settings.lock_rhythm)
            || self.ui.project.sections.iter().any(|s| {
                s.locked
                    && s.start_beat < source.end_beat()
                    && s.start_beat + s.length_beats > source.start_beat
            });
        if locked {
            self.ui.set_rhythm_message("Unlock the source/take/overlapping section and finish recording before resetting interpreted edits.");
            return;
        }
        let Some(analysis) = self
            .ui
            .project
            .raw_idea(source.id)
            .and_then(|i| i.rhythm.as_ref())
        else {
            return;
        };
        if analysis.corrections.is_empty()
            && analysis.burst_corrections.is_empty()
            && analysis.locks.is_empty()
        {
            return;
        }
        self.stop_rhythm_preview();
        self.ui.checkpoint();
        let analysis = self
            .ui
            .project
            .raw_idea_mut(source.id)
            .unwrap()
            .rhythm
            .as_mut()
            .unwrap();
        analysis.corrections.clear();
        analysis.burst_corrections.clear();
        analysis.locks.clear();
        self.ui.project_changed();
        self.ui.set_rhythm_message("Interpreted corrections and lane locks reset as one Undo. Raw hits, bursts and WAV are preserved; Detect can refresh stale geometry.");
    }
    pub(super) fn cancel_pending_rhythm_preview(&mut self, resume: bool) -> bool {
        if self.rhythm_preview_checkpoint.is_none() {
            return false;
        }
        self.rhythm_jobs.cancel();
        self.ui.set_rhythm_pending(false);
        self.restore_rhythm_checkpoint(resume);
        true
    }
    fn restore_rhythm_checkpoint(&mut self, resume: bool) {
        if let Some(checkpoint) = self.rhythm_preview_checkpoint.take()
            && let Some(engine) = &self.engine
        {
            engine.seek(checkpoint.position);
            if resume && checkpoint.playing {
                engine.play();
            }
        }
    }
    pub(super) fn cancel_rhythm(&mut self) {
        self.cancel_pending_rhythm_preview(true);
        self.rhythm_jobs.cancel();
        self.ui.set_rhythm_pending(false);
        self.ui.set_rhythm_message("Rhythm operation cancelled; recordings, saved evidence and previous alternatives preserved.");
    }
    pub(super) fn stop_rhythm_preview(&mut self) {
        self.cancel_pending_rhythm_preview(true);
        if self.idea_preview.is_some_and(|p| p.rhythm) {
            self.stop_idea_preview(true);
        }
        self.ui.set_rhythm_previewing(false);
    }
    pub(super) fn start_rhythm_task(&mut self, task: RhythmTask) {
        if self.composition_recording()
            || self.analysis_jobs.pending()
            || self.harmony_jobs.pending()
            || self.bass_jobs.pending()
            || self.cache_runtime.locked()
        {
            self.ui.set_rhythm_message(
                "Finish the take, composition job or cache maintenance before Rhythm Capture.",
            );
            return;
        }
        if self.rhythm_jobs.pending() {
            self.ui.set_rhythm_message(
                "Wait for this operation or cancel it before starting another.",
            );
            return;
        }
        let settings = self.ui.project.rhythm_settings.clone();
        if let Err(error) = settings.validate() {
            self.ui.set_rhythm_result(Err(error));
            return;
        }
        let Some(source) = settings
            .source
            .and_then(|id| self.ui.project.find_clip(id))
            .cloned()
        else {
            self.ui
                .set_rhythm_result(Err("Choose an audio source on an Idea layer first".into()));
            return;
        };
        if !self.ui.project.tracks.iter().any(|t| {
            t.kind == TrackKind::Idea
                && t.clips
                    .iter()
                    .any(|c| c.id == source.id && matches!(c.content, ClipContent::Audio { .. }))
        }) {
            self.ui.set_rhythm_result(Err(
                "Rhythm source must be an audio clip on an Idea layer".into()
            ));
            return;
        }
        if matches!(task, RhythmTask::Analyze)
            && (source.locked
                || self
                    .ui
                    .project
                    .raw_idea(source.id)
                    .is_some_and(|i| i.settings.locked || i.settings.lock_rhythm))
        {
            self.ui.set_rhythm_result(Err(
                "Unlock the source/take rhythm before replacing detected evidence".into(),
            ));
            return;
        }
        let preview = if matches!(task, RhythmTask::Preview(_) | RhythmTask::Apply(_)) {
            let Some(preview) = self.ui.rhythm_preview().cloned() else {
                return;
            };
            if preview.signature != rhythm::input_signature(&self.ui.project, &settings) {
                self.ui.set_rhythm_message(
                    "Alternative is stale; Generate again before Preview or Apply.",
                );
                return;
            }
            Some(preview)
        } else {
            None
        };
        let project = self.ui.project.clone();
        let source_signature = rhythm::source_signature(&project, &source);
        let input_signature = rhythm::input_signature(&project, &settings);
        let directory = self.directory.clone();
        let (request, cancelled) = self.rhythm_jobs.start();
        if matches!(task, RhythmTask::Preview(_)) {
            let position = self
                .idea_preview
                .map_or_else(|| self.position(), |p| p.position);
            let playing = self.idea_preview.map_or_else(
                || self.engine.as_ref().is_some_and(|e| e.status().playing),
                |p| p.playing,
            );
            self.stop_idea_preview(false);
            if let Some(engine) = &self.engine {
                engine.pause();
                engine.seek(position);
            }
            self.rhythm_preview_checkpoint = Some(RhythmPreviewCheckpoint {
                request,
                position,
                playing,
            });
        } else {
            self.stop_idea_preview(true);
        }
        self.ui.set_rhythm_pending(true);
        self.ui
            .set_rhythm_preview_verifying(matches!(task, RhythmTask::Preview(_)));
        let (tx, rx) = mpsc::channel();
        self.jobs.push(rx);
        std::thread::spawn(move || {
            let result = (|| {
                let wave = read_source_window(&project, &source, &directory, &cancelled)?;
                match task {
                    RhythmTask::Calibrate(class) => rhythm::calibrate_cancellable(
                        &wave,
                        class,
                        &project.drum_calibration,
                        Some(&cancelled),
                    )
                    .map(RhythmOutcome::Calibration),
                    RhythmTask::Analyze => {
                        let mut analysis = rhythm::analyze_cancellable(
                            &project,
                            &source,
                            &wave,
                            &project.drum_calibration,
                            Some(&cancelled),
                        )?;
                        analysis = merge_detected_analysis(&project, &source, analysis)?;
                        Ok(RhythmOutcome::Analysis(Box::new(analysis)))
                    }
                    RhythmTask::Generate | RhythmTask::Preview(_) | RhythmTask::Apply(_) => {
                        let analysis = project
                            .raw_idea(source.id)
                            .and_then(|i| i.rhythm.as_ref())
                            .ok_or("Detect this rhythm source first")?;
                        if analysis.audio_fingerprint
                            != rhythm::waveform_fingerprint_cancellable(&wave, Some(&cancelled))?
                        {
                            return Err("The WAV content changed since detection. Analyze it again before generating, previewing or applying MIDI.".into());
                        }
                        match task {
                            RhythmTask::Generate => {
                                rhythm::generate_cancellable(&project, &settings, Some(&cancelled))
                                    .map(|p| RhythmOutcome::Generated(Box::new(p)))
                            }
                            RhythmTask::Preview(index) => {
                                rhythm::preview_project(
                                    &project,
                                    preview.as_ref().unwrap(),
                                    index,
                                    settings.target,
                                )?;
                                Ok(RhythmOutcome::VerifiedPreview(index))
                            }
                            RhythmTask::Apply(index) => {
                                rhythm::apply_candidate(
                                    &project,
                                    preview.as_ref().unwrap(),
                                    index,
                                    settings.target,
                                )?;
                                Ok(RhythmOutcome::VerifiedApply(index))
                            }
                            _ => unreachable!(),
                        }
                    }
                }
            })();
            let _ = tx.send(JobResult::Rhythm {
                request,
                project: project.id,
                source: source.id,
                source_signature,
                input_signature,
                result,
            });
        });
    }
    pub(super) fn finish_rhythm_task(
        &mut self,
        request: Uuid,
        project: Uuid,
        source: Uuid,
        source_signature: &str,
        input_signature: &str,
        result: Result<RhythmOutcome, String>,
    ) -> bool {
        if !self.rhythm_jobs.finish(request) {
            return false;
        }
        self.ui.set_rhythm_pending(false);
        if self.composition_recording() {
            self.rhythm_preview_checkpoint = None;
            self.ui.set_rhythm_message("Recording started during the operation; previous evidence and arrangement preserved.");
            return false;
        }
        if project != self.ui.project.id
            || self.ui.project.rhythm_settings.source != Some(source)
            || self
                .ui
                .project
                .find_clip(source)
                .is_none_or(|c| rhythm::source_signature(&self.ui.project, c) != source_signature)
            || rhythm::input_signature(&self.ui.project, &self.ui.project.rhythm_settings)
                != input_signature
        {
            self.restore_rhythm_checkpoint(true);
            self.ui.set_rhythm_message("Source, calibration, locks or controls changed during work. The current project is preserved; retry with current settings.");
            return false;
        }
        match result {
            Ok(RhythmOutcome::Calibration(template)) => {
                let mut bank = self.ui.project.drum_calibration.clone();
                if let Err(error) = bank.set_template(template) {
                    self.ui.set_rhythm_result(Err(error));
                    return false;
                }
                self.ui.checkpoint();
                self.ui.project.drum_calibration = bank;
                self.ui.project_changed();
                self.ui.set_rhythm_message("Calibration saved as one Undo. Detect again to classify with the current templates.");
                true
            }
            Ok(RhythmOutcome::Analysis(analysis)) => {
                if self
                    .ui
                    .project
                    .raw_idea(source)
                    .is_some_and(|i| i.settings.locked || i.settings.lock_rhythm)
                    || self.ui.project.find_clip(source).is_some_and(|c| c.locked)
                {
                    self.ui.set_rhythm_message(
                        "Source was locked during detection; previous evidence preserved.",
                    );
                    return false;
                }
                self.ui.checkpoint();
                self.ui.project.ensure_raw_idea(source).rhythm = Some(*analysis);
                self.ui.project_changed();
                self.ui.set_rhythm_message("Detected evidence saved. Review Unknown/classes, timing, accents and pulse counts, then Generate.");
                true
            }
            Ok(RhythmOutcome::Generated(preview)) => {
                self.ui.set_rhythm_result(Ok(*preview));
                true
            }
            Ok(RhythmOutcome::VerifiedApply(index)) => {
                self.apply_verified_rhythm(index);
                true
            }
            Ok(RhythmOutcome::VerifiedPreview(index)) => {
                let checkpoint = self
                    .rhythm_preview_checkpoint
                    .take()
                    .filter(|c| c.request == request);
                self.preview_verified_rhythm(index, checkpoint);
                true
            }
            Err(error) => {
                self.restore_rhythm_checkpoint(true);
                self.ui.set_rhythm_result(Err(error));
                false
            }
        }
    }
    fn apply_verified_rhythm(&mut self, index: usize) {
        if self.composition_recording() {
            self.ui.set_rhythm_message("Finish recording before Apply.");
            return;
        }
        let Some(preview) = self.ui.rhythm_preview().cloned() else {
            return;
        };
        match rhythm::apply_candidate(
            &self.ui.project,
            &preview,
            index,
            self.ui.rhythm_audition_track(),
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
                    .and_then(|t| t.clips.first())
                    .map(|c| c.id)
                {
                    self.ui.select_clip(clip);
                }
                self.message = "Applied source-linked drum MIDI as one Undo. WAV, raw hits and earlier MIDI remain intact.".into();
            }
            Err(error) => self.ui.set_rhythm_message(error),
        }
    }
    fn preview_verified_rhythm(
        &mut self,
        index: usize,
        checkpoint: Option<RhythmPreviewCheckpoint>,
    ) {
        if self.composition_recording() {
            self.ui
                .set_rhythm_message("Finish recording before Preview.");
            return;
        }
        let Some(preview) = self.ui.rhythm_preview().cloned() else {
            return;
        };
        let audition = match rhythm::preview_project(
            &self.ui.project,
            &preview,
            index,
            self.ui.rhythm_audition_track(),
        ) {
            Ok(p) => p,
            Err(e) => {
                self.ui.set_rhythm_message(e);
                return;
            }
        };
        let source = self
            .ui
            .project
            .find_clip(preview.settings.source.unwrap())
            .unwrap();
        let (start, end) = (source.start_beat, source.end_beat());
        let previous = self.idea_preview;
        let position = checkpoint.map_or_else(
            || previous.map_or_else(|| self.position(), |p| p.position),
            |p| p.position,
        );
        let playing = checkpoint.map_or_else(
            || {
                previous.map_or_else(
                    || self.engine.as_ref().is_some_and(|e| e.status().playing),
                    |p| p.playing,
                )
            },
            |p| p.playing,
        );
        self.stop_idea_preview(false);
        self.reset_live_notes();
        let Some(engine) = &self.engine else {
            self.ui
                .set_rhythm_message("Open Audio settings to hear the chosen VST3 drum instrument.");
            return;
        };
        let request = Uuid::new_v4();
        match engine.preview(request, &audition, &self.directory, start, end) {
            Ok(()) => {
                self.idea_preview = Some(IdeaPreviewSession {
                    request,
                    source: self.ui.project.id,
                    mode: IdeaPreviewMode::Interpreted,
                    position,
                    playing,
                    harmony: false,
                    bass: false,
                    rhythm: true,
                    mix: false,
                    auto_mix: false,
                    master: false,
                });
                self.ui.set_rhythm_previewing(true);
                self.sync_needed = false;
                self.ui.set_rhythm_message("Auditioning MIDI through the chosen drum VST; original arrangement and transport checkpoint are preserved.");
            }
            Err(error) => {
                engine.seek(position);
                if playing {
                    engine.play();
                }
                self.ui.set_rhythm_message(error);
            }
        }
    }
}
