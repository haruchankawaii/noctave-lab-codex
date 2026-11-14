//! Installed-plugin regression for consecutive BBC browser drops. Run this
//! ignored test alone: it executes third-party native code, but opens neither
//! an audio device nor an editor, and never reads or writes user preferences.
use super::*;

struct WorkerGuard {
    shared: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
}

impl Drop for WorkerGuard {
    fn drop(&mut self) {
        self.shared.running.store(false, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            // A broken native DLL must not hang the entire test executable.
            let _ = finish_worker(worker, Duration::from_secs(2));
        }
    }
}

#[derive(Default)]
struct Progress {
    frames: usize,
    last_frame: Option<std::time::Instant>,
    maximum_gap: Duration,
}

impl Progress {
    fn drain(&mut self, consumer: &mut rtrb::Consumer<[f32; 2]>) {
        let now = std::time::Instant::now();
        let mut found = false;
        while let Ok(frame) = consumer.pop() {
            assert!(frame.iter().all(|sample| sample.is_finite()));
            self.frames += 1;
            found = true;
        }
        if let Some(previous) = self.last_frame {
            self.maximum_gap = self.maximum_gap.max(now.duration_since(previous));
        }
        if found {
            self.last_frame = Some(now);
        }
    }
}

fn wait_ready(
    track: Uuid,
    consumer: &mut rtrb::Consumer<[f32; 2]>,
    events: &Receiver<EngineEvent>,
    progress: &mut Progress,
) -> Duration {
    let started = std::time::Instant::now();
    loop {
        progress.drain(consumer);
        for event in events.try_iter() {
            match event {
                EngineEvent::InstrumentReady { track_id, .. } if track_id == track => {
                    return started.elapsed();
                }
                EngineEvent::InstrumentFailed {
                    track_id, error, ..
                } if track_id == track => {
                    panic!("Native instrument initialization failed: {error}");
                }
                EngineEvent::Message(message) => {
                    assert!(
                        !message.contains("Could not load")
                            && !message.contains("timed out")
                            && !message.contains("did not finish")
                            && !message.contains("failed"),
                        "Native instrument initialization failed: {message}"
                    );
                }
                _ => {}
            }
        }
        assert!(
            started.elapsed() < Duration::from_secs(12),
            "Second BBC readiness never arrived; consumed {} finite frames, maximum render gap {:?}",
            progress.frames,
            progress.maximum_gap
        );
        thread::sleep(Duration::from_millis(1));
    }
}

fn wait_expression(
    track: Uuid,
    consumer: &mut rtrb::Consumer<[f32; 2]>,
    events: &Receiver<EngineEvent>,
    progress: &mut Progress,
) -> f64 {
    let started = std::time::Instant::now();
    loop {
        progress.drain(consumer);
        for event in events.try_iter() {
            match event {
                EngineEvent::Parameters { track_id, values } if track_id == track => {
                    return values
                        .iter()
                        .find(|parameter| parameter.id == 10 && parameter.name == "Expression")
                        .expect("Installed BBC must expose its Expression parameter")
                        .value;
                }
                EngineEvent::Message(message) => {
                    assert!(
                        !message.contains("timed out") && !message.contains("did not finish"),
                        "Native controller query failed: {message}"
                    );
                }
                _ => {}
            }
        }
        assert!(
            started.elapsed() < Duration::from_secs(12),
            "BBC controller query timed out"
        );
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
#[ignore = "Requires DAW_TEST_BBC_REFERENCE pointing to an installed BBC PluginRef; run alone without editors or hardware"]
fn installed_bbc_two_browser_drops_keep_worker_rendering_and_instances_separate() {
    let reference_path = std::env::var_os("DAW_TEST_BBC_REFERENCE")
        .expect("Set DAW_TEST_BBC_REFERENCE to an installed BBC PluginRef JSON");
    let reference_bytes = std::fs::read(&reference_path).unwrap();
    let mut reference: crate::model::PluginRef = serde_json::from_slice(&reference_bytes).unwrap();
    assert!(reference.class_id.eq_ignore_ascii_case(BBC_SYMPHONY_CLASS));
    // A browser drag has no selected patch or state; it must still initialize
    // promptly. This fixture deliberately makes no audible-content claim.
    reference.state.clear();
    reference.parameters.clear();
    let directory = tempfile::tempdir().unwrap();
    let mut project = Project::new();
    let first = project.add_track(TrackKind::Midi);
    let track = project.find_track_mut(first).unwrap();
    track.plugin = Some(reference.clone());
    track.armed = true;
    track.monitor = true;

    let shared = Arc::new(Shared::default());
    shared.running.store(true, Ordering::Relaxed);
    #[cfg(feature = "ui-screenshot")]
    shared.validation_silent.store(true, Ordering::Relaxed);
    let (commands, incoming) = unbounded();
    let (event_sender, events) = unbounded();
    let (mut producer, mut consumer) = RingBuffer::new(BLOCK * 8);
    let (_unused_input_producer, input) = RingBuffer::new(BLOCK * 8);
    let worker_shared = shared.clone();
    let worker = thread::spawn(move || {
        render_worker(
            incoming,
            event_sender,
            worker_shared,
            &mut producer,
            input,
            48_000,
        )
    });
    let _guard = WorkerGuard {
        shared: shared.clone(),
        worker: Some(worker),
    };
    commands
        .send(Command::Project(
            project.clone(),
            directory.path().to_path_buf(),
            0,
        ))
        .unwrap();
    let mut initial = Progress::default();
    let first_ready = wait_ready(first, &mut consumer, &events, &mut initial);
    commands.send(Command::Parameter(first, 10, 0.375)).unwrap();
    commands.send(Command::GetParameters(first)).unwrap();
    assert!((wait_expression(first, &mut consumer, &events, &mut initial) - 0.375).abs() < 1e-6);

    let second = project.add_track(TrackKind::Midi);
    project.find_track_mut(first).unwrap().armed = false;
    let track = project.find_track_mut(second).unwrap();
    track.plugin = Some(reference);
    track.armed = true;
    track.monitor = true;
    // Mirror assign_instrument: the first instance remains monitored while a
    // second fresh instance of the same VST3 class is added to another UUID.
    let mut second_load = Progress {
        last_frame: Some(std::time::Instant::now()),
        ..Default::default()
    };
    commands
        .send(Command::Project(project, directory.path().to_path_buf(), 0))
        .unwrap();
    let second_ready = wait_ready(second, &mut consumer, &events, &mut second_load);
    eprintln!(
        "{}",
        serde_json::json!({
            "fixture": "two_consecutive_bbc_browser_drops_no_hardware",
            "first_ready_ms": first_ready.as_secs_f64() * 1000.0,
            "second_ready_ms": second_ready.as_secs_f64() * 1000.0,
            "frames_during_second_load": second_load.frames,
            "maximum_render_gap_ms": second_load.maximum_gap.as_secs_f64() * 1000.0,
            "audio_device_opened": false,
            "editor_opened": false,
            "audible_content_asserted": false,
        })
    );
    assert!(
        second_load.maximum_gap < Duration::from_millis(250),
        "Adding BBC #2 blocked replenishing the output ring for {:?}; existing tracks must keep rendering during native initialization",
        second_load.maximum_gap
    );
    commands
        .send(Command::Parameter(second, 10, 0.875))
        .unwrap();
    commands.send(Command::GetParameters(second)).unwrap();
    assert!(
        (wait_expression(second, &mut consumer, &events, &mut second_load) - 0.875).abs() < 1e-6
    );
    commands.send(Command::GetParameters(first)).unwrap();
    assert!(
        (wait_expression(first, &mut consumer, &events, &mut second_load) - 0.375).abs() < 1e-6,
        "BBC #2 took over BBC #1's controller or recreated its initial state"
    );
    assert_eq!(std::fs::read(reference_path).unwrap(), reference_bytes);
    assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 0);
}

fn render_installed_phase(renderer: &mut Renderer, frames: usize) -> (f32, f64) {
    let mut output = [[0.0; 2]; BLOCK];
    let mut peak = 0.0_f32;
    let mut maximum_ms = 0.0_f64;
    for _ in 0..frames.div_ceil(BLOCK) {
        renderer.poll_instrument_startups();
        for event in renderer.instrument_events.drain(..) {
            if let EngineEvent::InstrumentFailed { error, .. } = event {
                panic!("Native BBC startup failed: {error}");
            }
        }
        let started = std::time::Instant::now();
        renderer.render(&[], &mut output).unwrap();
        maximum_ms = maximum_ms.max(started.elapsed().as_secs_f64() * 1000.0);
        for sample in output.iter().flatten() {
            assert!(sample.is_finite(), "Native BBC output became nonfinite");
            peak = peak.max(sample.abs());
        }
        // This is a live-mode sample-library probe. Wall time allows vendor
        // streaming/timers to work; it makes no physical callback claim.
        thread::sleep(Duration::from_millis(2));
    }
    (peak, maximum_ms)
}

#[test]
#[ignore = "Requires an audible DAW_TEST_BBC_REFERENCE; optional DAW_TEST_BBC_SECOND_REFERENCE; run alone without editors or hardware"]
fn installed_bbc_two_saved_patches_both_sound_and_first_instance_survives_second_load() {
    let reference_path = std::env::var_os("DAW_TEST_BBC_REFERENCE")
        .expect("Set DAW_TEST_BBC_REFERENCE to an audible installed BBC PluginRef JSON");
    let second_path =
        std::env::var_os("DAW_TEST_BBC_SECOND_REFERENCE").unwrap_or_else(|| reference_path.clone());
    let reference_bytes = std::fs::read(&reference_path).unwrap();
    let second_bytes = std::fs::read(&second_path).unwrap();
    let reference: crate::model::PluginRef = serde_json::from_slice(&reference_bytes).unwrap();
    let second_reference: crate::model::PluginRef = serde_json::from_slice(&second_bytes).unwrap();
    assert!(reference.class_id.eq_ignore_ascii_case(BBC_SYMPHONY_CLASS));
    assert!(
        second_reference
            .class_id
            .eq_ignore_ascii_case(BBC_SYMPHONY_CLASS)
    );
    assert!(!reference.state.is_empty() && !second_reference.state.is_empty());
    let directory = tempfile::tempdir().unwrap();
    let mut project = Project::new();
    let first = project.add_track(TrackKind::Midi);
    let track = project.find_track_mut(first).unwrap();
    track.plugin = Some(reference);
    track.armed = true;
    track.monitor = true;
    let mut renderer = Renderer::new(project.clone(), directory.path(), 48_000).unwrap();
    renderer.live_inputs_active = true;
    let first_instance = renderer.tracks[0].plugin.as_ref().unwrap().instance_id();
    render_installed_phase(&mut renderer, 144_000);
    renderer.queue_live_note(first, 60, 0.6, true);
    let initial = render_installed_phase(&mut renderer, 48_000);
    assert!(
        initial.0 > 1e-5,
        "Single BBC saved patch was already silent; two-instance audio evidence is unavailable"
    );
    renderer.stop();

    let second = project.add_track(TrackKind::Midi);
    project.find_track_mut(first).unwrap().armed = false;
    let track = project.find_track_mut(second).unwrap();
    track.plugin = Some(second_reference);
    track.armed = true;
    track.monitor = true;
    let load_started = std::time::Instant::now();
    renderer
        .set_project(project.clone(), directory.path())
        .unwrap();
    while renderer.tracks[1].plugin.is_none() {
        render_installed_phase(&mut renderer, BLOCK);
        assert!(
            load_started.elapsed() < Duration::from_secs(12),
            "Second saved BBC patch never became ready"
        );
    }
    let second_load_ms = load_started.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(
        renderer.tracks[0].plugin.as_ref().unwrap().instance_id(),
        first_instance,
        "Assigning BBC #2 recreated BBC #1 and lost its native selected patch"
    );
    assert_ne!(
        renderer.tracks[1].plugin.as_ref().unwrap().instance_id(),
        first_instance,
        "Both MIDI tracks shared one native BBC processor"
    );
    render_installed_phase(&mut renderer, 144_000);
    let mut phases = Vec::new();
    for (phase, track, other) in [
        ("first_after_second_load", first, second),
        ("second", second, first),
    ] {
        renderer.stop();
        project.find_track_mut(track).unwrap().solo = true;
        project.find_track_mut(other).unwrap().solo = false;
        renderer
            .set_project(project.clone(), directory.path())
            .unwrap();
        // Exclude the prior instrument's release tail from each solo result.
        render_installed_phase(&mut renderer, 48_000);
        renderer.queue_live_note(track, 60, 0.6, true);
        let (peak, maximum_ms) = render_installed_phase(&mut renderer, 48_000);
        phases.push(
            serde_json::json!({"phase": phase, "peak": peak, "maximum_render_ms": maximum_ms}),
        );
        assert!(
            peak > 1e-5,
            "Saved BBC {phase} patch received MIDI but stayed silent"
        );
    }
    eprintln!(
        "{}",
        serde_json::json!({
            "fixture": "two_bbc_saved_patches_live_mode_no_hardware",
            "initial_peak": initial.0,
            "second_load_ms": second_load_ms,
            "phases": phases,
            "audio_device_opened": false,
            "editor_opened": false,
            "distinct_native_instances": true,
            "physical_callback_continuity_asserted": false,
        })
    );
    assert_eq!(std::fs::read(reference_path).unwrap(), reference_bytes);
    assert_eq!(std::fs::read(second_path).unwrap(), second_bytes);
    assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 0);
}

#[cfg(feature = "ui-screenshot")]
fn wait_engine_ready(engine: &Engine, track: Uuid, total_started: std::time::Instant) -> Duration {
    let started = std::time::Instant::now();
    loop {
        for event in engine.events.try_iter() {
            match event {
                EngineEvent::InstrumentReady { track_id, .. } if track_id == track => {
                    return started.elapsed();
                }
                EngineEvent::InstrumentFailed { error, .. } => {
                    panic!("BBC native startup failed: {error}")
                }
                _ => {}
            }
        }
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "BBC {track} never became ready"
        );
        assert!(
            total_started.elapsed() < Duration::from_secs(55),
            "Two-BBC callback probe exceeded its overall bound"
        );
        thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(feature = "ui-screenshot")]
fn probe_engine_note(engine: &Engine, track: Uuid, note: u8) -> f32 {
    let started = std::time::Instant::now();
    let mut peak = 0.0_f32;
    while peak <= 1e-5 && started.elapsed() < Duration::from_secs(4) {
        engine.note(track, note, 0.5, true);
        for _ in 0..4 {
            thread::sleep(Duration::from_millis(100));
            let status = engine.status();
            assert!(status.output_peak.is_finite());
            assert!(
                !status.monitoring_active,
                "Probe accidentally routed live input to output"
            );
            peak = peak.max(status.output_peak);
        }
        engine.note(track, note, 0.0, false);
    }
    peak
}

#[cfg(feature = "ui-screenshot")]
fn measure_engine_phase(engine: &Engine, phase: &str) -> serde_json::Value {
    thread::sleep(Duration::from_millis(500));
    let initial = engine.status();
    let initial_frames = engine.shared.output_frames_consumed.load(Ordering::Relaxed);
    let initial_calls = engine.shared.test_render_calls.load(Ordering::Relaxed);
    let initial_late = engine.shared.test_render_late_calls.load(Ordering::Relaxed);
    let started = std::time::Instant::now();
    let mut minimum_queue = initial.output_queue_frames;
    let mut peak = initial.output_peak;
    let mut failures = Vec::new();
    for _ in 0..50 {
        thread::sleep(Duration::from_millis(100));
        let status = engine.status();
        assert!(!status.monitoring_active);
        assert!(status.output_peak.is_finite());
        minimum_queue = minimum_queue.min(status.output_queue_frames);
        peak = peak.max(status.output_peak);
        for event in engine.events.try_iter() {
            if let EngineEvent::InstrumentFailed { error, .. } = event {
                failures.push(error);
            }
        }
    }
    let final_status = engine.status();
    let elapsed = started.elapsed().as_secs_f64();
    let frames = engine
        .shared
        .output_frames_consumed
        .load(Ordering::Relaxed)
        .saturating_sub(initial_frames);
    serde_json::json!({
        "phase": phase, "seconds": elapsed,
        "sample_rate": engine.settings.sample_rate,
        "callback_frames": final_status.output_buffer_frames,
        "engine_period_frames": final_status.output_engine_period,
        "queue_target_frames": final_status.output_target_frames,
        "minimum_sampled_queue_frames": minimum_queue,
        "underruns_delta": final_status.underruns.saturating_sub(initial.underruns),
        "callback_clock_ratio": frames as f64 / elapsed / f64::from(engine.settings.sample_rate),
        "output_frames": frames,
        "render_calls": engine.shared.test_render_calls.load(Ordering::Relaxed).saturating_sub(initial_calls),
        "render_late_calls": engine.shared.test_render_late_calls.load(Ordering::Relaxed).saturating_sub(initial_late),
        "peak": peak,
        "position_start_beats": initial.position_beats,
        "position_end_beats": final_status.position_beats,
        "instrument_failures": failures,
    })
}

#[test]
#[cfg(feature = "ui-screenshot")]
#[ignore = "Requires isolated DAW_TEST_AUDIO_SETTINGS and audible DAW_TEST_BBC_REFERENCE; opens physical output silently, no editor/input route/recording"]
fn installed_two_bbc_physical_callback_continuity_silent() {
    let total_started = std::time::Instant::now();
    let settings_path = std::env::var_os("DAW_TEST_AUDIO_SETTINGS")
        .expect("Set DAW_TEST_AUDIO_SETTINGS to an isolated ASIO or WASAPI settings JSON");
    let reference_path = std::env::var_os("DAW_TEST_BBC_REFERENCE")
        .expect("Set DAW_TEST_BBC_REFERENCE to an audible installed BBC PluginRef JSON");
    let second_path =
        std::env::var_os("DAW_TEST_BBC_SECOND_REFERENCE").unwrap_or_else(|| reference_path.clone());
    let settings_bytes = std::fs::read(&settings_path).unwrap();
    let reference_bytes = std::fs::read(&reference_path).unwrap();
    let second_bytes = std::fs::read(&second_path).unwrap();
    let settings: AudioSettings = serde_json::from_slice(&settings_bytes).unwrap();
    let reference: crate::model::PluginRef = serde_json::from_slice(&reference_bytes).unwrap();
    let second_reference: crate::model::PluginRef = serde_json::from_slice(&second_bytes).unwrap();
    assert!(reference.class_id.eq_ignore_ascii_case(BBC_SYMPHONY_CLASS));
    assert!(
        second_reference
            .class_id
            .eq_ignore_ascii_case(BBC_SYMPHONY_CLASS)
    );
    assert!(!reference.state.is_empty() && !second_reference.state.is_empty());
    let directory = tempfile::tempdir().unwrap();
    let mut project = Project::new();
    project.name = "Isolated two-BBC silent physical callback probe".into();
    project.loop_region = Some([0.0, 16.0]);
    let first = project.add_track(TrackKind::Midi);
    let track = project.find_track_mut(first).unwrap();
    track.plugin = Some(reference);
    track.armed = true;
    track.monitor = true;
    track.clips.push(crate::model::Clip::midi(
        "Synthetic first BBC chord",
        0.0,
        16.0,
        [48, 55, 60]
            .into_iter()
            .map(|pitch| crate::model::Note {
                pitch,
                velocity: 0.5,
                start_beat: 0.0,
                length_beats: 15.0,
                string_position: None,
            })
            .collect(),
    ));
    let engine = Engine::new(settings).unwrap();
    // The empty engine is silent until this store. All subsequent output is
    // silenced at the hardware conversion; premute peaks still measure DSP.
    engine
        .shared
        .validation_silent
        .store(true, Ordering::SeqCst);
    engine.update_project(&project, directory.path());
    let first_ready = wait_engine_ready(&engine, first, total_started);
    let first_peak = probe_engine_note(&engine, first, 60);
    assert!(
        first_peak > 1e-5,
        "First saved BBC patch did not become audible"
    );
    engine.stop();
    engine.flush().unwrap();
    thread::sleep(Duration::from_millis(500));
    let before_second = engine.status();
    let before_frames = engine.shared.output_frames_consumed.load(Ordering::Relaxed);
    let second = project.add_track(TrackKind::Midi);
    project.find_track_mut(first).unwrap().armed = false;
    let track = project.find_track_mut(second).unwrap();
    track.plugin = Some(second_reference);
    track.armed = true;
    track.monitor = true;
    track.clips.push(crate::model::Clip::midi(
        "Synthetic second BBC chord",
        0.0,
        16.0,
        [60, 67, 72]
            .into_iter()
            .map(|pitch| crate::model::Note {
                pitch,
                velocity: 0.5,
                start_beat: 0.0,
                length_beats: 15.0,
                string_position: None,
            })
            .collect(),
    ));
    engine.update_project(&project, directory.path());
    let second_ready = wait_engine_ready(&engine, second, total_started);
    let after_second = engine.status();
    let startup_underruns = after_second
        .underruns
        .saturating_sub(before_second.underruns);
    let startup_frames = engine
        .shared
        .output_frames_consumed
        .load(Ordering::Relaxed)
        .saturating_sub(before_frames);
    // Solo the second patch to avoid treating the first note's release tail as
    // evidence that the second instrument loaded sample content.
    project.find_track_mut(second).unwrap().solo = true;
    engine.update_project(&project, directory.path());
    engine.flush().unwrap();
    thread::sleep(Duration::from_millis(300));
    let second_peak = probe_engine_note(&engine, second, 72);
    assert!(
        second_peak > 1e-5,
        "Second saved BBC patch received MIDI but stayed silent"
    );
    project.find_track_mut(second).unwrap().solo = false;
    engine.update_project(&project, directory.path());
    engine.stop();
    engine.flush().unwrap();
    let stopped = measure_engine_phase(&engine, "two_bbc_stopped");
    engine.play();
    engine.flush().unwrap();
    let playing = measure_engine_phase(&engine, "two_bbc_playing");
    engine.stop();
    engine.flush().unwrap();
    let report = serde_json::json!({
        "fixture": "two_bbc_physical_callback_silent",
        "backend": format!("{:?}", engine.settings.backend),
        "first_ready_ms": first_ready.as_secs_f64() * 1000.0,
        "second_ready_ms": second_ready.as_secs_f64() * 1000.0,
        "second_load_underruns_delta": startup_underruns,
        "second_load_output_frames": startup_frames,
        "first_readiness_peak": first_peak,
        "second_solo_readiness_peak": second_peak,
        "phases": [stopped, playing],
        "hardware_output_silent": true,
        "editor_opened": false,
        "input_routed": false,
        "recording_started": false,
    });
    eprintln!("{report}");
    drop(engine);
    assert_eq!(std::fs::read(settings_path).unwrap(), settings_bytes);
    assert_eq!(std::fs::read(reference_path).unwrap(), reference_bytes);
    assert_eq!(std::fs::read(second_path).unwrap(), second_bytes);
    assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 0);
    assert!(total_started.elapsed() < Duration::from_secs(60));
    for phase in report["phases"].as_array().unwrap() {
        assert_eq!(
            phase["underruns_delta"], 0,
            "Steady callback underruns: {phase}"
        );
        assert!(phase["instrument_failures"].as_array().unwrap().is_empty());
        assert!(
            (0.95..1.05).contains(&phase["callback_clock_ratio"].as_f64().unwrap()),
            "Callback clock changed: {phase}"
        );
    }
    assert!(report["phases"][1]["peak"].as_f64().unwrap() > 1e-5);
}
