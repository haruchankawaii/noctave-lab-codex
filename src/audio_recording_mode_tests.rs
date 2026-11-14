//! Regression cases for the live renderer/monitor/capture integration.
use super::*;
use crate::effects::{AudioEffect, EffectKind, EffectSettings, PitchQuality};

fn monitored_project() -> (Project, Uuid) {
    let mut project = Project::new();
    let id = project.add_track(TrackKind::Audio);
    let track = project.find_track_mut(id).unwrap();
    track.armed = true;
    track.monitor = true;
    track.audio_input = Some(AudioInputSource::Mono1);
    (project, id)
}

fn runtime(project: &Project, directory: &Path, enabled: bool) -> Renderer {
    let mut renderer = Renderer::new(Project::new(), directory, 48_000).unwrap();
    renderer.live_inputs_active = true;
    renderer.auto_low_latency_recording = enabled;
    renderer.set_project(project.clone(), directory).unwrap();
    renderer
}

#[test]
fn live_mode_changes_actual_impulse_latency_while_offline_and_preview_keep_original_graph() {
    let (mut project, _) = monitored_project();
    let backing = project.add_track(TrackKind::Midi);
    project
        .find_track_mut(backing)
        .unwrap()
        .effects
        .push(AudioEffect::new(EffectKind::PitchShift));
    project
        .master_effects
        .push(AudioEffect::new(EffectKind::GuitarDenoise));
    let saved = serde_json::to_vec(&project).unwrap();
    let mut live = runtime(&project, Path::new("."), true);
    let mut offline = Renderer::new(project.clone(), Path::new("."), 48_000).unwrap();
    assert!(live.recording_mode.active);
    assert_eq!(live.recording_mode.bypassed_effects.len(), 2);
    assert_eq!(live.max_latency, 0);
    assert_eq!(
        offline.max_latency,
        PitchQuality::Live.latency_frames() + 512
    );
    assert!(!offline.recording_mode.active);
    assert_eq!(serde_json::to_vec(&live.project).unwrap(), saved);
    assert_ne!(serde_json::to_vec(&live.effective_project).unwrap(), saved);

    let mut input = vec![[0.0; 2]; 4_096];
    input[0] = [0.125, -0.5];
    let mut actual = vec![[0.0; 2]; input.len()];
    let mut reference = actual.clone();
    live.render(&input, &mut actual).unwrap();
    offline.render(&input, &mut reference).unwrap();
    assert_eq!(actual[0], [0.125; 2]);
    assert!(actual[1..].iter().all(|frame| *frame == [0.0; 2]));
    assert!(
        reference[..offline.max_latency]
            .iter()
            .all(|frame| frame.iter().all(|sample| sample.abs() < 1e-6)),
        "pre-latency peak {}",
        reference[..offline.max_latency]
            .iter()
            .flatten()
            .map(|sample| sample.abs())
            .fold(0.0_f32, f32::max)
    );
    assert!(
        reference[offline.max_latency..]
            .iter()
            .flatten()
            .any(|sample| sample.abs() > 1e-7)
    );

    live.direct_monitoring = true;
    live.render(&input, &mut actual).unwrap();
    assert!(
        actual.iter().all(|frame| *frame == [0.0; 2]),
        "A temporarily bypassed FFT must not duplicate the callback dry route"
    );
    let dry = direct_monitoring::matrix(&live.effective_project, AudioInputSource::Stereo);
    assert_eq!(
        direct_monitoring::mix_matrix(actual[0], input[0], dry),
        [0.125; 2]
    );

    live.recording_mode_allowed = false;
    live.set_project(project.clone(), Path::new(".")).unwrap();
    assert!(
        !live.recording_mode.active,
        "Preview must use original effect intent"
    );
    assert_eq!(live.max_latency, offline.max_latency);
    assert_eq!(serde_json::to_vec(&live.effective_project).unwrap(), saved);
    live.recording_mode_allowed = true;
    live.set_project(project.clone(), Path::new(".")).unwrap();
    assert!(live.recording_mode.active);
    assert_eq!(live.max_latency, 0);
    assert_eq!(serde_json::to_vec(&project).unwrap(), saved);
}

#[test]
fn disarm_and_opt_out_restore_latest_parameters_order_and_manual_bypass() {
    let (mut project, id) = monitored_project();
    let track = project.find_track_mut(id).unwrap();
    track.effects.push(AudioEffect::new(EffectKind::PitchShift));
    project
        .master_effects
        .push(AudioEffect::new(EffectKind::GuitarDenoise));
    let mut live = runtime(&project, Path::new("."), true);
    assert_eq!(live.max_latency, 0);

    if let EffectSettings::PitchShift {
        quality, semitones, ..
    } = &mut project.tracks[0].effects[0].settings
    {
        *quality = PitchQuality::Detail;
        *semitones = -7.0;
    }
    let pitch_id = project.tracks[0].effects[0].id;
    project.tracks[0]
        .effects
        .insert(0, AudioEffect::new(EffectKind::Gain));
    project.master_effects[0].enabled = false;
    let edited = serde_json::to_vec(&project).unwrap();
    live.set_project(project.clone(), Path::new(".")).unwrap();
    assert_eq!(live.max_latency, 0);
    assert_eq!(live.recording_mode.bypassed_effects.len(), 1);
    assert_eq!(serde_json::to_vec(&live.project).unwrap(), edited);
    assert_eq!(live.tracks[0].track.effects[1].id, pitch_id);

    project.tracks[0].armed = false;
    live.set_project(project.clone(), Path::new(".")).unwrap();
    assert!(!live.recording_mode.active);
    assert_eq!(live.max_latency, PitchQuality::Detail.latency_frames());
    assert!(live.effective_project.tracks[0].effects[1].enabled);
    assert!(!live.effective_project.master_effects[0].enabled);
    project.tracks[0].armed = true;
    live.set_project(project.clone(), Path::new(".")).unwrap();
    assert_eq!(live.max_latency, 0);
    live.auto_low_latency_recording = false;
    live.set_project(project.clone(), Path::new(".")).unwrap();
    assert_eq!(live.max_latency, PitchQuality::Detail.latency_frames());
    assert_eq!(
        serde_json::to_vec(&live.effective_project).unwrap(),
        serde_json::to_vec(&project).unwrap()
    );
    assert!(!live.effective_project.master_effects[0].enabled);
}

#[test]
fn overlapping_monitor_routes_stay_aligned_when_fft_bypass_leaves_a_gain_processor() {
    let (mut project, a) = monitored_project();
    project
        .find_track_mut(a)
        .unwrap()
        .effects
        .push(AudioEffect::new(EffectKind::PitchShift));
    let b = project.add_track(TrackKind::Audio);
    let track = project.find_track_mut(b).unwrap();
    track.armed = true;
    track.monitor = true;
    track.audio_input = Some(AudioInputSource::Mono1);
    track.effects.push(AudioEffect::new(EffectKind::Gain));
    track.gain = 0.5;
    let c = project.add_track(TrackKind::Audio);
    let track = project.find_track_mut(c).unwrap();
    track.armed = true;
    track.monitor = true;
    track.audio_input = Some(AudioInputSource::Mono2);
    track.gain = 0.25;
    let mut live = runtime(&project, Path::new("."), true);
    live.direct_monitoring = true;
    assert_eq!(live.max_latency, 0);
    let mask = direct_monitoring::worker_source_mask(&live.effective_project);
    assert_eq!(mask, 1);
    let matrix = direct_monitoring::matrix(&live.effective_project, AudioInputSource::Stereo);
    assert_eq!(matrix, [[0.0, 0.25], [0.0, 0.25]]);
    let mut input = [[0.0; 2]; BLOCK];
    input[0] = [0.125, -0.25];
    let mut output = [[0.0; 2]; BLOCK];
    live.render(&input, &mut output).unwrap();
    assert_eq!(
        output[0], [0.1875; 2],
        "Parallel Input1 lanes must sum at one sample"
    );
    assert!(output[1..].iter().all(|frame| *frame == [0.0; 2]));
    let complete = direct_monitoring::mix_matrix(output[0], input[0], matrix);
    assert_eq!(
        complete, [0.125; 2],
        "Independent dry Input2 must join once"
    );
}

#[test]
fn unarmed_native_cache_remains_the_backing_source_under_temporary_effect_bypass() {
    let directory = tempfile::tempdir().unwrap();
    let (mut project, _) = monitored_project();
    let backing = project.add_track(TrackKind::Midi);
    let track = project.find_track_mut(backing).unwrap();
    track.native_instrument = Some(NativeInstrument::Synth(Default::default()));
    track.effects.push(AudioEffect::new(EffectKind::PitchShift));
    let source = directory.path().join("cached-backing.wav");
    let mut writer = hound::WavWriter::create(
        &source,
        hound::WavSpec {
            channels: 2,
            sample_rate: 48_000,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        },
    )
    .unwrap();
    for _ in 0..1_024 {
        writer.write_sample(0.0625_f32).unwrap();
        writer.write_sample(-0.03125_f32).unwrap();
    }
    writer.finalize().unwrap();
    let bytes = std::fs::read(&source).unwrap();
    project.tracks[1].render_cache = Some(crate::model::TrackRenderCache {
        path: source.to_string_lossy().into_owned(),
        signature: project.render_signature(&project.tracks[1]),
        length_beats: 1.0,
        storage: crate::cache::CacheStorage::Persistent,
    });
    let saved = serde_json::to_vec(&project).unwrap();
    let mut live = runtime(&project, directory.path(), true);
    assert!(live.tracks[1].frozen);
    assert!(live.tracks[1].synth.is_none());
    assert_eq!(live.max_latency, 0);
    live.play();
    let mut output = [[0.0; 2]; BLOCK];
    live.render(&[], &mut output).unwrap();
    assert!(output.iter().all(|frame| *frame == [0.0625, -0.03125]));
    assert_eq!(serde_json::to_vec(&live.project).unwrap(), saved);
    assert_eq!(std::fs::read(&source).unwrap(), bytes);
    let offline = Renderer::new(project.clone(), directory.path(), 48_000).unwrap();
    assert!(offline.tracks[1].frozen);
    assert_eq!(offline.max_latency, PitchQuality::Live.latency_frames());
}

#[test]
fn wet_to_dry_publish_waits_for_old_queue_and_inflight_callback_without_advancing_capture() {
    let (mut project, id) = monitored_project();
    project
        .find_track_mut(id)
        .unwrap()
        .effects
        .push(AudioEffect::new(EffectKind::PitchShift));
    let mut live = runtime(&project, Path::new("."), false);
    let shared = Shared::default();
    shared.output_engine_period.store(128, Ordering::Relaxed);
    shared.output_buffer_frames.store(256, Ordering::Relaxed);
    shared.output_frames_consumed.store(1_000, Ordering::SeqCst);
    publish_monitor_graph(&shared, &live, 384, 0);
    assert_eq!(shared.worker_monitor_mask.load(Ordering::SeqCst), 1);
    assert_eq!(
        shared.monitor_direct_block_until[0].load(Ordering::SeqCst),
        0
    );
    assert!(!shared.monitor_direct_active.load(Ordering::Relaxed));
    live.auto_low_latency_recording = true;
    live.set_project(project.clone(), Path::new(".")).unwrap();
    publish_monitor_graph(&shared, &live, 384, 0);
    assert_eq!(shared.worker_monitor_mask.load(Ordering::SeqCst), 0);
    assert!(shared.monitor_direct_active.load(Ordering::Relaxed));
    assert_eq!(
        shared.monitor_direct_block_until[0].load(Ordering::SeqCst),
        1_640
    );
    assert_eq!(
        shared.monitor_direct_block_until[1].load(Ordering::SeqCst),
        0
    );
    assert_eq!(shared.output_frames_consumed.load(Ordering::SeqCst), 1_000);
    assert!(shared.recording_mode.lock().unwrap().active);
    assert_eq!(
        shared.monitor_matrix.snapshot().unwrap(),
        [[1.0, 0.0], [1.0, 0.0]]
    );
    let parallel = [[1.0, 0.5], [1.0, 0.5]];
    assert_eq!(
        monitor_matrix_at_frame(&shared, parallel, 1_639),
        [[0.0, 0.5], [0.0, 0.5]],
        "Independent Input2 must remain dry while Input1 wet tail drains"
    );
    assert_eq!(monitor_matrix_at_frame(&shared, parallel, 1_640), parallel);
    shared.output_frames_consumed.store(1_640, Ordering::SeqCst);
    publish_monitor_graph(&shared, &live, 256, 0);
    assert_eq!(
        shared.monitor_direct_block_until[0].load(Ordering::SeqCst),
        1_640,
        "Repeated dry updates must not postpone a completed transition"
    );

    // A late graph load must not overwrite a newer UI routing transaction.
    live.auto_low_latency_recording = false;
    live.set_project(project, Path::new(".")).unwrap();
    shared.monitor_revision.store(2, Ordering::SeqCst);
    write_monitor_matrix(&shared, [[0.0; 2]; 2]);
    let route_revision = shared.monitor_route_revision.load(Ordering::SeqCst);
    assert!(!publish_monitor_graph(&shared, &live, 384, 1));
    assert_eq!(shared.monitor_matrix.snapshot().unwrap(), [[0.0; 2]; 2]);
    assert_eq!(shared.worker_monitor_mask.load(Ordering::SeqCst), 0);
    assert!(shared.recording_mode.lock().unwrap().active);
    assert_eq!(
        shared.monitor_route_revision.load(Ordering::SeqCst),
        route_revision
    );

    // Exercise the same refresh helper used for every callback frame: routing
    // removal in the middle of a packet must silence its remaining samples.
    write_monitor_matrix(&shared, [[1.0, 0.0], [1.0, 0.0]]);
    let mut seen_revision = 0;
    let mut matrix = [[0.0; 2]; 2];
    let mut packet = [[0.0; 2]; 8];
    for (index, output) in packet.iter_mut().enumerate() {
        if index == 4 {
            write_monitor_matrix(&shared, [[0.0; 2]; 2]);
        }
        refresh_monitor_matrix(&shared, &mut seen_revision, &mut matrix);
        *output = direct_monitoring::mix_matrix([0.0; 2], [0.25, -0.5], matrix);
    }
    assert_eq!(packet[..4], [[0.25; 2]; 4]);
    assert_eq!(packet[4..], [[0.0; 2]; 4]);
}

struct WorkerGuard {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}
impl Drop for WorkerGuard {
    fn drop(&mut self) {
        self.shared.running.store(false, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = finish_worker(thread, Duration::from_secs(2));
        }
    }
}

#[test]
fn automatic_mode_worker_keeps_raw_recording_samples_when_render_queue_is_full() {
    let directory = tempfile::tempdir().unwrap();
    let destination = directory.path().join("raw-take.wav");
    let (mut project, id) = monitored_project();
    project.tracks[0].audio_input = Some(AudioInputSource::Stereo);
    project.tracks[0].gain = 0.1;
    project.tracks[0].pan = 1.0;
    project.tracks[0]
        .effects
        .push(AudioEffect::new(EffectKind::PitchShift));
    project
        .master_effects
        .push(AudioEffect::new(EffectKind::GuitarDenoise));
    let saved = serde_json::to_vec(&project).unwrap();
    let shared = Arc::new(Shared::default());
    shared.running.store(true, Ordering::Relaxed);
    shared.direct_monitor.store(true, Ordering::Relaxed);
    shared
        .auto_low_latency_recording
        .store(true, Ordering::Relaxed);
    let (commands, receiver) = unbounded();
    let (events, event_receiver) = unbounded();
    let (mut output, _consumer) = RingBuffer::new(BLOCK);
    for _ in 0..BLOCK {
        output.push([0.0; 2]).unwrap();
    }
    let (mut capture, input) = RingBuffer::new(BLOCK * 4);
    let worker_shared = shared.clone();
    let thread = thread::spawn(move || {
        render_worker(receiver, events, worker_shared, &mut output, input, 48_000)
    });
    let _guard = WorkerGuard {
        shared: shared.clone(),
        thread: Some(thread),
    };
    commands
        .send(Command::Project(
            project.clone(),
            directory.path().to_path_buf(),
            0,
        ))
        .unwrap();
    commands
        .send(Command::RecordMany(
            vec![AudioRecordTarget {
                track_id: id,
                path: destination.clone(),
                input_source: AudioInputSource::Stereo,
            }],
            3.0,
        ))
        .unwrap();
    let (done, completion) = bounded(1);
    commands.send(Command::Barrier(done)).unwrap();
    completion.recv_timeout(Duration::from_secs(3)).unwrap();
    assert!(shared.recording_mode.lock().unwrap().active);
    assert_eq!(
        shared.recording_mode.lock().unwrap().bypassed_effects.len(),
        2
    );
    let cutoff = std::time::Instant::now();
    request_recording_stop(&shared, cutoff);
    let beginning = cutoff - Duration::from_millis(20);
    let expected: Vec<_> = (0..256)
        .map(|index| [index as f32 / 1_024.0, -0.125])
        .collect();
    for (index, samples) in expected.iter().enumerate() {
        capture
            .push(CapturedFrame {
                source_key: 0,
                samples: *samples,
                at: beginning + Duration::from_micros(index as u64),
            })
            .unwrap();
    }
    capture
        .push(CapturedFrame {
            source_key: 0,
            samples: [0.875; 2],
            at: cutoff + Duration::from_nanos(1),
        })
        .unwrap();
    commands.send(Command::StopRecord(cutoff)).unwrap();
    let (done, completion) = bounded(1);
    commands.send(Command::Barrier(done)).unwrap();
    completion.recv_timeout(Duration::from_secs(3)).unwrap();
    assert!(event_receiver.try_iter().any(|event| matches!(event, EngineEvent::RecordingComplete {track_id,frames:256,..} if track_id==id)));
    assert_eq!(load_wave(destination).unwrap().samples, expected);
    assert_eq!(serde_json::to_vec(&project).unwrap(), saved);
}

#[test]
#[ignore = "Requires an explicitly selected Windows audio device; plays only quiet synthetic audio"]
fn real_audio_automatic_recording_mode_restores_racks_and_keeps_measured_preview_full() {
    let settings_path = std::env::var("DAW_TEST_AUDIO_SETTINGS")
        .expect("Set DAW_TEST_AUDIO_SETTINGS to isolated device settings");
    let mut settings: AudioSettings =
        serde_json::from_slice(&std::fs::read(settings_path).unwrap()).unwrap();
    settings.auto_low_latency_recording = true;
    let directory = tempfile::tempdir().unwrap();
    let mut project = Project::new();
    project.master_gain = 0.05;
    project.loop_region = Some([0.0, 8.0]);
    let track_id = project.add_track(TrackKind::Midi);
    let track = project.find_track_mut(track_id).unwrap();
    track.gain = 0.1;
    track.native_instrument = Some(NativeInstrument::Synth(
        crate::synth::SynthSettings::default(),
    ));
    track.clips.push(crate::model::Clip::midi(
        "Quiet synthetic validation",
        0.0,
        8.0,
        vec![crate::model::Note {
            pitch: 60,
            start_beat: 0.0,
            length_beats: 7.5,
            velocity: 0.5,
            string_position: None,
        }],
    ));
    track.effects.push(AudioEffect::new(EffectKind::PitchShift));
    project
        .master_effects
        .push(AudioEffect::new(EffectKind::GuitarDenoise));
    let project_path = directory.path().join("synthetic.noctave");
    project.save(&project_path).unwrap();
    let bytes = std::fs::read(&project_path).unwrap();
    let original = serde_json::to_vec(&project).unwrap();
    let mut engine = Engine::new(settings).unwrap();
    engine.update_project(&project, directory.path());
    engine.flush().unwrap();
    engine.play();
    let audible = |engine: &Engine| {
        let mut peak = 0.0_f32;
        for _ in 0..10 {
            thread::sleep(Duration::from_millis(50));
            peak = peak.max(engine.status().output_peak);
        }
        assert!(peak > 1e-6, "Expected quiet synthetic output, peak {peak}");
        peak
    };
    let full_peak = audible(&engine);
    assert!(!engine.status().recording_mode.active);
    project.find_track_mut(track_id).unwrap().armed = true;
    engine.update_project(&project, directory.path());
    engine.flush().unwrap();
    assert!(engine.status().recording_mode.active);
    assert_eq!(engine.status().recording_mode.bypassed_effects.len(), 2);
    let low_latency_peak = audible(&engine);

    // Measured A/B uses the full effects even when the source document is armed.
    engine
        .preview(Uuid::new_v4(), &project, directory.path(), 0.0, 4.0)
        .unwrap();
    engine.flush().unwrap();
    assert!(!engine.status().recording_mode.active);
    let preview_peak = audible(&engine);
    engine.stop();
    engine.update_project(&project, directory.path());
    engine.flush().unwrap();
    assert!(engine.status().recording_mode.active);
    assert_eq!(engine.status().recording_mode.bypassed_effects.len(), 2);
    engine.play();
    let restored_peak = audible(&engine);
    project.find_track_mut(track_id).unwrap().armed = false;
    engine.update_project(&project, directory.path());
    engine.flush().unwrap();
    assert!(!engine.status().recording_mode.active);
    project.find_track_mut(track_id).unwrap().armed = true;
    engine.set_auto_low_latency_recording(false);
    engine.update_project(&project, directory.path());
    engine.flush().unwrap();
    assert!(!engine.status().recording_mode.active);
    let opted_out_peak = audible(&engine);
    let status = engine.status();
    eprintln!(
        "{}",
        serde_json::json!({
            "fixture":"quiet synthetic", "sample_rate":engine.settings.sample_rate,
            "callback_frames":status.output_engine_period, "queue_target_frames":status.output_target_frames,
            "bypassed_effects_while_armed":2, "full_peak":full_peak, "low_latency_peak":low_latency_peak,
            "preview_peak":preview_peak, "restored_peak":restored_peak, "opted_out_peak":opted_out_peak,
            "physical_loopback_measured":false,
        })
    );
    engine.stop();
    assert_eq!(std::fs::read(&project_path).unwrap(), bytes);
    project.find_track_mut(track_id).unwrap().armed = false;
    assert_eq!(serde_json::to_vec(&project).unwrap(), original);
}
