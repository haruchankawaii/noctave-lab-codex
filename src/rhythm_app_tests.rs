use super::*;

fn kick_wave() -> model::WaveData {
    let rate = 48_000;
    let mut samples = vec![[0.0; 2]; rate as usize * 2];
    for start in [0.1, 0.5, 0.9, 1.3] {
        for i in 0..3_840 {
            let time = i as f32 / rate as f32;
            let value = (std::f32::consts::TAU * 90.0 * time).sin() * (-time * 45.0).exp() * 0.3;
            samples[(start * rate as f64) as usize + i] = [value, value];
        }
    }
    model::WaveData {
        samples,
        sample_rate: rate,
    }
}
fn write_wave(path: &Path, wave: &model::WaveData) {
    let mut writer = hound::WavWriter::create(
        path,
        hound::WavSpec {
            channels: 2,
            sample_rate: wave.sample_rate,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        },
    )
    .unwrap();
    for frame in &wave.samples {
        for value in frame {
            writer.write_sample(*value).unwrap();
        }
    }
    writer.finalize().unwrap();
}
fn fixture() -> (tempfile::TempDir, App, Uuid, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("performed.wav");
    write_wave(&path, &kick_wave());
    let mut app = crate::tests::offline_app(dir.path());
    let track = app.ui.project.add_track(TrackKind::Idea);
    let source = Clip {
        id: Uuid::new_v4(),
        name: "Four performed kicks".into(),
        start_beat: 0.0,
        length_beats: 4.0,
        source_offset_beats: 0.0,
        locked: false,
        source_clip: None,
        audio_edit: Default::default(),
        warp_source: None,
        midi_controls: Vec::new(),
        content: ClipContent::Audio {
            path: "performed.wav".into(),
            peaks: vec![0.3; 16],
            source_duration_seconds: 2.0,
        },
    };
    let id = source.id;
    app.ui.project.find_track_mut(track).unwrap().role = Some("Drums".into());
    app.ui
        .project
        .find_track_mut(track)
        .unwrap()
        .clips
        .push(source);
    app.ui.project.rhythm_settings.source = Some(id);
    (dir, app, id, path)
}
fn wait(app: &mut App) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while app.rhythm_jobs.pending() {
        assert!(Instant::now() < deadline, "Rhythm worker did not finish");
        app.events();
        std::thread::sleep(Duration::from_millis(2));
    }
}
fn detect(app: &mut App) {
    app.perform(UiAction::CalibrateDrums {
        class: rhythm::DrumClass::Kick,
    });
    wait(app);
    assert!(app.ui.project.drum_calibration.has(rhythm::DrumClass::Kick));
    app.perform(UiAction::AnalyzeRhythm);
    wait(app);
    let analysis = app
        .ui
        .project
        .raw_idea(app.ui.project.rhythm_settings.source.unwrap())
        .unwrap()
        .rhythm
        .as_ref()
        .unwrap();
    assert_eq!(analysis.raw_hits.len(), 4);
    assert!(
        analysis
            .raw_hits
            .iter()
            .all(|hit| hit.class == rhythm::DrumClass::Kick)
    );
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
fn real_workers_detect_generate_and_apply_as_one_undo_without_changing_wave_or_evidence() {
    let (_dir, mut app, source, path) = fixture();
    let bytes = std::fs::read(&path).unwrap();
    detect(&mut app);
    let before = serde_json::to_value(&app.ui.project).unwrap();
    app.playback_start = 11.0;
    app.perform(UiAction::GenerateRhythm);
    wait(&mut app);
    assert!(app.ui.rhythm_preview().unwrap().candidates[0].notes.len() >= 4);
    assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), before);
    app.perform(UiAction::ApplyRhythm { candidate: 0 });
    wait(&mut app);
    let track = app
        .ui
        .project
        .tracks
        .iter()
        .find(|t| t.role.as_deref() == Some("drums"))
        .unwrap();
    assert_eq!(track.clips[0].source_clip, Some(source));
    assert_eq!(app.playback_start, 11.0);
    assert_eq!(std::fs::read(path).unwrap(), bytes);
    undo(&mut app);
    assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), before);
}

#[test]
fn external_wave_edit_rejects_generation_and_apply_with_no_project_mutation() {
    let (_dir, mut app, _source, path) = fixture();
    detect(&mut app);
    app.perform(UiAction::GenerateRhythm);
    wait(&mut app);
    let before = serde_json::to_value(&app.ui.project).unwrap();
    let mut changed = kick_wave();
    changed.samples[10_000][0] += 0.01;
    write_wave(&path, &changed);
    app.perform(UiAction::GenerateRhythm);
    wait(&mut app);
    assert!(
        app.ui.rhythm_preview().is_some(),
        "Old alternatives remain reviewable"
    );
    app.perform(UiAction::ApplyRhythm { candidate: 0 });
    wait(&mut app);
    assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), before);
    assert_eq!(app.ui.project.tracks.len(), 1);
}

#[test]
fn cancelled_old_completion_cannot_publish_over_new_work_or_restart_stopped_preview() {
    let (_dir, mut app, source, _path) = fixture();
    detect(&mut app);
    let signature =
        rhythm::source_signature(&app.ui.project, app.ui.project.find_clip(source).unwrap());
    let input = rhythm::input_signature(&app.ui.project, &app.ui.project.rhythm_settings);
    let (old, cancelled) = app.rhythm_jobs.start();
    app.rhythm_preview_checkpoint = Some(RhythmPreviewCheckpoint {
        request: old,
        position: 9.0,
        playing: true,
    });
    app.ui.set_rhythm_pending(true);
    app.ui.set_rhythm_preview_verifying(true);
    app.perform(UiAction::Pause);
    assert!(cancelled.load(Ordering::Relaxed));
    assert!(app.rhythm_preview_checkpoint.is_none());
    assert!(!app.finish_rhythm_task(
        old,
        app.ui.project.id,
        source,
        &signature,
        &input,
        Ok(RhythmOutcome::VerifiedPreview(0))
    ));
    assert!(app.idea_preview.is_none());
    let (new, _) = app.rhythm_jobs.start();
    assert!(!app.finish_rhythm_task(
        old,
        app.ui.project.id,
        source,
        &signature,
        &input,
        Err("old".into())
    ));
    assert!(app.rhythm_jobs.pending());
    assert!(app.rhythm_jobs.finish(new));
}

#[test]
fn stop_preview_cancels_pending_verification_and_keeps_other_analysis_jobs() {
    let (_dir, mut app, _source, _path) = fixture();
    let (request, cancel) = app.rhythm_jobs.start();
    app.rhythm_preview_checkpoint = Some(RhythmPreviewCheckpoint {
        request,
        position: 8.0,
        playing: false,
    });
    app.perform(UiAction::StopRhythmPreview);
    assert!(cancel.load(Ordering::Relaxed));
    assert!(!app.rhythm_jobs.pending());
    app.rhythm_jobs.start();
    app.perform(UiAction::StopRhythmPreview);
    assert!(
        app.rhythm_jobs.pending(),
        "Stopping audition does not cancel a separate detection job"
    );
}

#[test]
fn late_recording_guard_and_stale_controls_never_commit_evidence() {
    let (_dir, mut app, source, _path) = fixture();
    let clip = app.ui.project.find_clip(source).unwrap().clone();
    let analysis = rhythm::analyze_cancellable(
        &app.ui.project,
        &clip,
        &kick_wave(),
        &app.ui.project.drum_calibration,
        None,
    )
    .unwrap();
    let signature = rhythm::source_signature(&app.ui.project, &clip);
    let input = rhythm::input_signature(&app.ui.project, &app.ui.project.rhythm_settings);
    let (request, _) = app.rhythm_jobs.start();
    let track = app.ui.project.add_track(TrackKind::Midi);
    app.takes.insert(
        track,
        MidiTake {
            track,
            start: 0.0,
            notes: vec![],
            controls: vec![],
            active: HashMap::new(),
            positions: HashMap::new(),
            started_at: Instant::now(),
            original_cache: None,
        },
    );
    assert!(!app.finish_rhythm_task(
        request,
        app.ui.project.id,
        source,
        &signature,
        &input,
        Ok(RhythmOutcome::Analysis(Box::new(analysis.clone())))
    ));
    assert!(app.ui.project.raw_idea(source).is_none());
    app.takes.clear();
    let (request, _) = app.rhythm_jobs.start();
    app.ui.project.rhythm_settings.seed += 1;
    assert!(!app.finish_rhythm_task(
        request,
        app.ui.project.id,
        source,
        &signature,
        &input,
        Ok(RhythmOutcome::Analysis(Box::new(analysis)))
    ));
    assert!(app.ui.project.raw_idea(source).is_none());
}

#[test]
fn stale_protected_capture_has_explicit_reset_and_undo_preserves_raw_data() {
    let (_dir, mut app, source, path) = fixture();
    detect(&mut app);
    let analysis = app
        .ui
        .project
        .raw_idea_mut(source)
        .unwrap()
        .rhythm
        .as_mut()
        .unwrap();
    rhythm::set_hit_correction(
        analysis,
        &rhythm::HitCorrection {
            index: 0,
            velocity: Some(0.25),
            ..Default::default()
        },
    )
    .unwrap();
    rhythm::set_lock(
        analysis,
        rhythm::RhythmLock {
            class: Some(rhythm::DrumClass::Kick),
            start_beat: 0.0,
            end_beat: 4.0,
        },
        true,
    )
    .unwrap();
    app.ui.project.find_clip_mut(source).unwrap().start_beat = 4.0;
    let before = serde_json::to_value(&app.ui.project).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    app.perform(UiAction::AnalyzeRhythm);
    wait(&mut app);
    assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), before);
    let raw = app
        .ui
        .project
        .raw_idea(source)
        .unwrap()
        .rhythm
        .as_ref()
        .unwrap()
        .raw_hits
        .clone();
    app.perform(UiAction::ResetRhythmEdits);
    assert_eq!(
        app.ui
            .project
            .raw_idea(source)
            .unwrap()
            .rhythm
            .as_ref()
            .unwrap()
            .raw_hits,
        raw
    );
    undo(&mut app);
    assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), before);
    app.perform(UiAction::ResetRhythmEdits);
    app.perform(UiAction::AnalyzeRhythm);
    wait(&mut app);
    let analysis = app
        .ui
        .project
        .raw_idea(source)
        .unwrap()
        .rhythm
        .as_ref()
        .unwrap();
    assert_eq!(
        analysis.signature,
        rhythm::source_signature(&app.ui.project, app.ui.project.find_clip(source).unwrap())
    );
    assert_eq!(std::fs::read(path).unwrap(), bytes);
}

#[test]
fn recalibration_cannot_reclassify_locked_lanes_or_song_sections_during_detection_merge() {
    let (_dir, mut app, source, _path) = fixture();
    detect(&mut app);
    let clip = app.ui.project.find_clip(source).unwrap().clone();
    let analysis = app
        .ui
        .project
        .raw_idea_mut(source)
        .unwrap()
        .rhythm
        .as_mut()
        .unwrap();
    rhythm::set_lock(
        analysis,
        rhythm::RhythmLock {
            class: Some(rhythm::DrumClass::Kick),
            start_beat: 0.0,
            end_beat: 4.0,
        },
        true,
    )
    .unwrap();
    let mut new = analysis.clone();
    new.raw_hits[0].class = rhythm::DrumClass::Snare;
    assert!(merge_detected_analysis(&app.ui.project, &clip, new.clone()).is_err());
    app.ui
        .project
        .raw_idea_mut(source)
        .unwrap()
        .rhythm
        .as_mut()
        .unwrap()
        .locks
        .clear();
    let mut section = model::SongSection::new("Protected", 0.0, 4.0);
    section.locked = true;
    app.ui.project.sections.push(section);
    assert!(merge_detected_analysis(&app.ui.project, &clip, new).is_err());
}

#[test]
fn bounded_reader_uses_source_seconds_offset_and_tempo_duration_and_supports_pcm24() {
    let (dir, mut app, source, path) = fixture();
    let rate = 48_000;
    let mut writer = hound::WavWriter::create(
        &path,
        hound::WavSpec {
            channels: 1,
            sample_rate: rate,
            bits_per_sample: 24,
            sample_format: hound::SampleFormat::Int,
        },
    )
    .unwrap();
    for i in 0..rate * 6 {
        writer
            .write_sample(if i < rate { 838_860_i32 } else { 4_194_304 })
            .unwrap();
    }
    writer.finalize().unwrap();
    app.ui
        .project
        .find_clip_mut(source)
        .unwrap()
        .source_offset_beats = 2.0;
    app.ui.project.find_clip_mut(source).unwrap().start_beat = 8.0;
    app.ui
        .project
        .set_tempo_map(vec![model::TempoPoint::new(
            8.0,
            80.0,
            model::TempoCurve::Step,
        )])
        .unwrap();
    let clip = app.ui.project.find_clip(source).unwrap();
    let cancel = AtomicBool::new(false);
    let wave = read_source_window(&app.ui.project, clip, dir.path(), &cancel).unwrap();
    assert!((wave.samples[0][0] - 0.5).abs() < 1e-6);
    assert_eq!(wave.samples[0][0], wave.samples[0][1]);
    assert!(
        (wave.duration_seconds()
            - app
                .ui
                .project
                .seconds_between(clip.start_beat, clip.end_beat()))
        .abs()
            < 1.0 / rate as f64
    );
    cancel.store(true, Ordering::Relaxed);
    assert!(
        read_source_window(&app.ui.project, clip, dir.path(), &cancel)
            .unwrap_err()
            .contains("cancelled")
    );
    let mut large = clip.clone();
    large.length_beats = 5000.0;
    assert!(
        read_source_window(&app.ui.project, &large, dir.path(), &AtomicBool::new(false)).is_err()
    );
}

#[test]
fn portable_save_rebases_current_capture_keeps_wave_identity_and_stale_capture_stays_stale() {
    let (dir, mut app, source, path) = fixture();
    detect(&mut app);
    let destination = tempfile::tempdir().unwrap();
    let old = app
        .ui
        .project
        .raw_idea(source)
        .unwrap()
        .rhythm
        .as_ref()
        .unwrap()
        .clone();
    let saved = app
        .ui
        .project
        .save_as(destination.path().join("session.json"), dir.path())
        .unwrap();
    let analysis = saved.raw_idea(source).unwrap().rhythm.as_ref().unwrap();
    assert_ne!(analysis.signature, old.signature);
    assert_eq!(
        analysis.signature,
        rhythm::source_signature(&saved, saved.find_clip(source).unwrap())
    );
    assert_eq!(analysis.audio_fingerprint, old.audio_fingerprint);
    assert_eq!(
        std::fs::read(path).unwrap(),
        std::fs::read(Project::resolve_audio_path(
            match &saved.find_clip(source).unwrap().content {
                ClipContent::Audio { path, .. } => path,
                _ => unreachable!(),
            },
            destination.path()
        ))
        .unwrap()
    );
    app.ui.project.find_clip_mut(source).unwrap().start_beat = 8.0;
    let stale = app
        .ui
        .project
        .save_as(destination.path().join("stale.json"), dir.path())
        .unwrap();
    assert_eq!(
        stale
            .raw_idea(source)
            .unwrap()
            .rhythm
            .as_ref()
            .unwrap()
            .signature,
        old.signature
    );
    assert_ne!(
        old.signature,
        rhythm::source_signature(&stale, stale.find_clip(source).unwrap())
    );
}
