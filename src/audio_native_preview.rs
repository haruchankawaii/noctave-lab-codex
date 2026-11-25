//! A separate native-only renderer for temporary accompaniment audition.
//! The arrangement renderer, instrument owners and unsaved VST state stay live.

use super::*;

const MAX_NATIVE_NOTES: usize = 196_608;

pub(super) struct NativePreview {
    pub(super) renderer: Box<Renderer>,
    pub(super) request: Uuid,
    completion_sent: bool,
}

impl NativePreview {
    pub(super) fn prepare(
        request: Uuid,
        project: &Project,
        directory: &Path,
        start: f64,
        end: f64,
        rate: u32,
    ) -> Result<Box<Self>, String> {
        project.validate()?;
        if !start.is_finite()
            || !end.is_finite()
            || start < 0.0
            || end <= start
            || end > 1_001_024.0
            || !(8_000..=384_000).contains(&rate)
        {
            return Err(
                "Native preview needs a bounded positive span and an 8–384 kHz rate".into(),
            );
        }
        let duration = project.seconds_between(start, end);
        if !duration.is_finite() || duration > 1800.0 {
            return Err(
                "Native audition supports at most 30 minutes; choose a shorter section".into(),
            );
        }
        if !(1..=3).contains(&project.tracks.len())
            || !project.master_effects.is_empty()
            || !project.routing.is_empty()
            || project.loop_region.is_some()
            || !project.raw_ideas.is_empty()
        {
            return Err("Native preview supports up to three native MIDI parts without source recordings, loops or master effects".into());
        }
        let mut note_count = 0usize;
        for track in &project.tracks {
            if track.kind != TrackKind::Midi
                || track.native_instrument.is_none()
                || track.plugin.is_some()
                || track.external_drum_rack.is_some()
                || track.external_drum_pad.is_some()
                || track.external_drum_legacy_plugin.is_some()
                || track.idea_preview_owner.is_some()
                || track.render_cache.is_some()
                || !track.effects.is_empty()
                || track.armed
                || track.monitor
                || track.clips.len() > 32
            {
                return Err("Native preview cannot load external instruments, audio, caches, effects or recording routes".into());
            }
            for clip in &track.clips {
                let ClipContent::Midi { notes } = &clip.content else {
                    return Err("Native preview accepts MIDI clips only".into());
                };
                note_count = note_count
                    .checked_add(notes.len())
                    .ok_or("Too many native preview notes")?;
                if note_count > MAX_NATIVE_NOTES
                    || clip.start_beat < start - 1e-7
                    || clip.start_beat + clip.length_beats > end + 1e-7
                    || clip.source_offset_beats != 0.0
                    || notes
                        .iter()
                        .any(|note| note.start_beat + note.length_beats > clip.length_beats + 1e-7)
                {
                    return Err(
                        "Native preview exceeds its section range or 196608-note limit".into(),
                    );
                }
            }
        }
        if note_count == 0 {
            return Err("Native preview contains no MIDI notes".into());
        }
        // Wavetables and drum storage are initialized on the caller, while the
        // existing device worker can continue supplying its original queue.
        let mut renderer = Box::new(Renderer::new(project.clone(), directory, rate)?);
        renderer.recording_mode_allowed = false;
        renderer.start_preview(request, start, end)?;
        Ok(Box::new(Self {
            renderer,
            request,
            completion_sent: false,
        }))
    }

    pub(super) fn active(&self) -> bool {
        self.renderer.playing || self.renderer.preview_drain.is_some()
    }

    pub(super) fn silence(&mut self) {
        self.renderer.stop();
        self.renderer.preview_finished_hold = true;
    }

    pub(super) fn complete_once(&mut self) -> Option<Uuid> {
        if self.completion_sent {
            None
        } else {
            self.completion_sent = true;
            Some(self.request)
        }
    }
}

#[cfg(test)]
#[derive(Debug, PartialEq)]
pub(super) struct OriginalSnapshot {
    project: Vec<u8>,
    position: f64,
    owners: Vec<(Uuid, usize)>,
}

#[cfg(test)]
impl OriginalSnapshot {
    pub(super) fn capture(renderer: &Renderer) -> Self {
        Self {
            project: serde_json::to_vec(&renderer.project).unwrap(),
            position: renderer.position,
            owners: renderer
                .tracks
                .iter()
                .map(|track| {
                    (
                        track.track.id,
                        track
                            .synth
                            .as_ref()
                            .map_or(0, |source| source as *const NativeProcessor as usize),
                    )
                })
                .collect(),
        }
    }
}

pub(super) fn supersedes(command: &Command) -> bool {
    matches!(
        command,
        Command::Project(..)
            | Command::NativePreview(_)
            | Command::SamplePreview { .. }
            | Command::StopNativePreview
            | Command::Preview { .. }
            | Command::ChordMapPreview(_)
            | Command::Play
            | Command::Pause(_)
            | Command::Stop
            | Command::Seek(_)
            | Command::Panic
            | Command::CountIn(..)
            | Command::CountInRecordMany { .. }
            | Command::RecordMany(..)
            | Command::Shutdown
            | Command::Note(..)
            | Command::Controller(..)
            | Command::Bend(..)
    ) || matches!(command, Command::MidiRecordingTracks(tracks) if !tracks.is_empty())
}

impl Engine {
    /// Audition bounded native MIDI without replacing the arrangement renderer
    /// or loading, unloading or recreating any original external instrument.
    /// Pause the transport first; the worker rejects concurrent playback/takes.
    pub fn preview_native(
        &self,
        request: Uuid,
        project: &Project,
        directory: &Path,
        start: f64,
        end: f64,
    ) -> Result<(), String> {
        if self.shared.recording.load(Ordering::Relaxed)
            || f64::from_bits(self.shared.count_in_beats_remaining.load(Ordering::Relaxed)) > 0.0
        {
            return Err("End the current take before auditioning native accompaniment".into());
        }
        let preview = NativePreview::prepare(
            request,
            project,
            directory,
            start,
            end,
            self.settings.sample_rate,
        )?;
        let _route = self.shared.monitor_route_write.lock().unwrap();
        self.shared.monitor_matrix.store([[0.0; 2]; 2]);
        self.shared
            .monitor_route_revision
            .fetch_add(1, Ordering::SeqCst);
        self.shared
            .monitor_direct_active
            .store(false, Ordering::Relaxed);
        // The cached monitor project and its revision remain the original
        // arrangement. Only the temporary native output route is different.
        self.commands
            .send(Command::NativePreview(preview))
            .map_err(|error| error.to_string())
    }

    pub fn stop_native_preview(&self) {
        let _ = self.commands.send(Command::StopNativePreview);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Clip, Note};
    use crate::synth::SynthPreset;

    fn project() -> Project {
        let mut project = Project::new();
        let id = project.add_track(TrackKind::Midi);
        let track = project.find_track_mut(id).unwrap();
        track.native_instrument = Some(NativeInstrument::Synth(SynthPreset::WarmKeys.settings()));
        track.clips.push(Clip::midi(
            "Native",
            2.0,
            0.5,
            vec![Note {
                pitch: 64,
                start_beat: 0.0,
                length_beats: 0.5,
                velocity: 0.8,
                string_position: None,
            }],
        ));
        project
    }

    #[test]
    fn native_preview_rejects_external_sources_routes_and_outside_notes() {
        let valid = project();
        let prepare = |project: &Project| {
            NativePreview::prepare(Uuid::new_v4(), project, Path::new("."), 2.0, 2.5, 16_000)
        };
        assert!(prepare(&valid).is_ok());
        let mut invalid = valid.clone();
        invalid.tracks[0].native_instrument = None;
        invalid.tracks[0].plugin = Some(crate::model::PluginRef {
            path: "must-not-load.vst3".into(),
            class_id: "0".repeat(32),
            name: "External".into(),
            state: vec![123; 4096],
            parameters: Default::default(),
        });
        assert!(prepare(&invalid).is_err());
        assert!(
            NativePreview::prepare(Uuid::new_v4(), &valid, Path::new("."), 2.0, 2.5, 384_000)
                .is_ok()
        );
        assert!(
            NativePreview::prepare(Uuid::new_v4(), &valid, Path::new("."), 2.0, 3603.0, 16_000)
                .err()
                .unwrap()
                .contains("30 minutes")
        );
        invalid = valid.clone();
        let bus = crate::routing::add_bus(&mut invalid, "Must not load").unwrap();
        invalid
            .routing
            .find_bus_mut(bus)
            .unwrap()
            .effects
            .push(crate::effects::AudioEffect::vst3(crate::model::PluginRef {
                path: "must-not-load.vst3".into(),
                class_id: "0".repeat(32),
                name: "External return".into(),
                state: vec![9; 4096],
                parameters: Default::default(),
            }));
        assert!(prepare(&invalid).is_err());
        invalid = valid.clone();
        let track = invalid.tracks[0].id;
        crate::routing::set_track_output(
            &mut invalid,
            track,
            crate::routing::RoutingDestination::None,
        )
        .unwrap();
        assert!(prepare(&invalid).is_err());
        invalid = valid.clone();
        invalid.tracks[0].armed = true;
        assert!(prepare(&invalid).is_err());
        invalid = valid.clone();
        invalid.tracks[0]
            .effects
            .push(crate::effects::AudioEffect::new(
                crate::effects::EffectKind::Gain,
            ));
        assert!(prepare(&invalid).is_err());
        invalid = valid.clone();
        invalid.loop_region = Some([2.0, 2.5]);
        assert!(prepare(&invalid).is_err());
        invalid = valid.clone();
        if let ClipContent::Midi { notes } = &mut invalid.tracks[0].clips[0].content {
            notes[0].length_beats = 0.6;
        }
        assert!(prepare(&invalid).is_err());
        invalid = valid.clone();
        if let ClipContent::Midi { notes } = &mut invalid.tracks[0].clips[0].content {
            notes.resize(MAX_NATIVE_NOTES + 1, notes[0].clone());
        }
        assert!(prepare(&invalid).is_err());
    }

    #[test]
    fn separate_native_renderer_preserves_original_owner_music_effects_and_position() {
        let original = project();
        let before = serde_json::to_vec(&original).unwrap();
        let mut renderer = Renderer::new(original.clone(), Path::new("."), 16_000).unwrap();
        renderer.position = 7.0;
        let owner = renderer.tracks[0].synth.as_ref().unwrap() as *const NativeProcessor;
        let request = Uuid::new_v4();
        let mut preview =
            NativePreview::prepare(request, &original, Path::new("."), 2.0, 2.5, 16_000).unwrap();
        let mut output = [[0.0; 2]; BLOCK];
        let mut peak = 0.0_f32;
        let mut complete = None;
        for _ in 0..40 {
            preview.renderer.render(&[], &mut output).unwrap();
            peak = peak.max(
                output
                    .iter()
                    .flatten()
                    .map(|sample| sample.abs())
                    .fold(0.0, f32::max),
            );
            complete = complete.or(preview.renderer.preview_complete.take());
        }
        assert!(peak > 1e-4);
        assert!(output.iter().flatten().all(|sample| *sample == 0.0));
        assert_eq!(complete, Some(request));
        assert!(!preview.active());
        assert_eq!(preview.renderer.position, 2.5);
        assert_eq!(renderer.position, 7.0);
        assert_eq!(
            renderer.tracks[0].synth.as_ref().unwrap() as *const NativeProcessor,
            owner
        );
        assert_eq!(serde_json::to_vec(&renderer.project).unwrap(), before);
        preview.silence();
        assert_eq!(renderer.position, 7.0);
    }

    struct Worker {
        commands: Sender<Command>,
        events: Receiver<EngineEvent>,
        shared: Arc<Shared>,
        output: rtrb::Consumer<[f32; 2]>,
        thread: Option<JoinHandle<()>>,
    }

    impl Worker {
        fn new(original: &Project) -> Self {
            let shared = Arc::new(Shared::default());
            shared.running.store(true, Ordering::Relaxed);
            shared
                .output_engine_period
                .store(BLOCK as u32, Ordering::Relaxed);
            shared.output_buffer_periods.store(1, Ordering::Relaxed);
            let (commands, receiver) = unbounded();
            let (events, event_receiver) = unbounded();
            let (mut producer, output) = RingBuffer::new(BLOCK);
            let (_capture, input) = RingBuffer::new(BLOCK);
            let worker_shared = shared.clone();
            let thread = thread::spawn(move || {
                render_worker(
                    receiver,
                    events,
                    worker_shared,
                    &mut producer,
                    input,
                    16_000,
                )
            });
            let worker = Self {
                commands,
                events: event_receiver,
                shared,
                output,
                thread: Some(thread),
            };
            worker
                .commands
                .send(Command::Project(original.clone(), PathBuf::from("."), 0))
                .unwrap();
            worker.commands.send(Command::Seek(7.0)).unwrap();
            worker.barrier();
            worker
        }

        fn barrier(&self) {
            let (done, completed) = bounded(1);
            self.commands.send(Command::Barrier(done)).unwrap();
            completed.recv_timeout(Duration::from_secs(3)).unwrap();
        }

        fn snapshot(&self) -> OriginalSnapshot {
            let (done, completed) = bounded(1);
            self.commands
                .send(Command::ProbeNativePreview(done))
                .unwrap();
            completed.recv_timeout(Duration::from_secs(3)).unwrap()
        }

        fn block(&mut self) -> Vec<[f32; 2]> {
            let deadline = std::time::Instant::now() + Duration::from_secs(3);
            let mut output = Vec::new();
            while output.len() < BLOCK && std::time::Instant::now() < deadline {
                if let Ok(frame) = self.output.pop() {
                    output.push(frame);
                } else {
                    thread::sleep(Duration::from_millis(1));
                }
            }
            assert_eq!(output.len(), BLOCK);
            output
        }

        fn preview(&self) -> Uuid {
            let request = Uuid::new_v4();
            self.commands
                .send(Command::NativePreview(
                    NativePreview::prepare(request, &project(), Path::new("."), 2.0, 2.5, 16_000)
                        .unwrap(),
                ))
                .unwrap();
            self.barrier();
            request
        }
    }

    impl Drop for Worker {
        fn drop(&mut self) {
            let _ = self.commands.send(Command::Shutdown);
            if let Some(thread) = self.thread.take() {
                assert!(finish_worker(thread, Duration::from_secs(2)));
            }
        }
    }

    #[test]
    fn native_preview_worker_preserves_original_owners_and_finishes_on_its_sample_clock() {
        let mut original = project();
        original
            .master_effects
            .push(crate::effects::AudioEffect::new(
                crate::effects::EffectKind::Gain,
            ));
        let mut worker = Worker::new(&original);
        let before = worker.snapshot();
        assert_ne!(before.owners[0].1, 0);
        let request = worker.preview();
        let mut peak = 0.0_f32;
        for _ in 0..40 {
            let output = worker.block();
            peak = peak.max(
                output
                    .iter()
                    .flatten()
                    .map(|value| value.abs())
                    .fold(0.0, f32::max),
            );
            assert!(output.iter().flatten().all(|value| value.is_finite()));
        }
        assert!(peak > 1e-4);
        assert_eq!(worker.snapshot(), before);
        assert_eq!(
            f64::from_bits(worker.shared.position.load(Ordering::Relaxed)),
            2.5
        );
        for _ in 0..3 {
            assert!(worker.block().iter().flatten().all(|value| *value == 0.0));
        }
        thread::sleep(Duration::from_millis(25));
        worker.barrier();
        assert_eq!(worker.events.try_iter().filter(|event| matches!(event, EngineEvent::PreviewFinished { request: completed } if *completed == request)).count(), 1);
        worker.commands.send(Command::StopNativePreview).unwrap();
        worker.barrier();
        for _ in 0..3 {
            worker.block();
        }
        assert_eq!(worker.snapshot(), before);
        assert_eq!(
            f64::from_bits(worker.shared.position.load(Ordering::Relaxed)),
            7.0
        );
        assert!(!worker.events.try_iter().any(|event| matches!(event, EngineEvent::PreviewFinished { request: completed } if completed == request)));
    }

    #[test]
    fn sample_audition_finishes_once_without_moving_or_rebuilding_the_project() {
        let mut worker = Worker::new(&project());
        let before = worker.snapshot();
        let request = Uuid::new_v4();
        let audio = crate::reference_audition::SampleAudition::single(
            vec![[0.25, -0.2]; BLOCK * 3 + 17],
            16_000,
        )
        .unwrap();
        worker.commands.send(Command::SamplePreview { request, audio }).unwrap();
        worker.barrier();
        let mut peak = 0.0_f32;
        for _ in 0..10 {
            let block = worker.block();
            peak = peak.max(block.iter().map(|frame| frame[0].abs()).fold(0.0, f32::max));
        }
        assert!(peak > 0.20);
        assert!(worker.block().iter().all(|frame| *frame == [0.0; 2]));
        assert_eq!(worker.snapshot(), before);
        assert_eq!(f64::from_bits(worker.shared.position.load(Ordering::Relaxed)), 7.0);
        assert_eq!(worker.events.try_iter().filter(|event|
            matches!(event, EngineEvent::PreviewFinished { request: completed } if *completed == request)
        ).count(), 1);
    }

    #[test]
    fn native_preview_worker_capture_guards_and_transport_cancel_without_replacing_sources() {
        let original = project();
        let worker = Worker::new(&original);
        let before = worker.snapshot();
        worker
            .commands
            .send(Command::MidiRecordingTracks(HashSet::from([original
                .tracks[0]
                .id])))
            .unwrap();
        let rejected = worker.preview();
        assert!(worker.events.try_iter().any(
            |event| matches!(event, EngineEvent::PreviewFinished { request } if request == rejected)
        ));
        assert_eq!(worker.snapshot(), before);
        worker
            .commands
            .send(Command::MidiRecordingTracks(HashSet::new()))
            .unwrap();
        worker
            .commands
            .send(Command::CountIn(Uuid::new_v4(), 4.0))
            .unwrap();
        let rejected = worker.preview();
        assert!(worker.events.try_iter().any(
            |event| matches!(event, EngineEvent::PreviewFinished { request } if request == rejected)
        ));
        worker.commands.send(Command::Stop).unwrap();
        for command in [
            Command::StopNativePreview,
            Command::Pause(7.0),
            Command::Seek(7.0),
            Command::Panic,
            Command::Stop,
            Command::Play,
        ] {
            worker.commands.send(Command::Pause(7.0)).unwrap();
            worker.preview();
            worker.commands.send(command).unwrap();
            worker.barrier();
            let after = worker.snapshot();
            assert_eq!(after.project, before.project);
            assert_eq!(after.owners, before.owners);
        }
    }

    #[test]
    #[cfg(feature = "ui-screenshot")]
    #[ignore = "Requires isolated DAW_TEST_AUDIO_SETTINGS; opens muted physical output without recording routes, plug-ins or preference writes"]
    fn native_preview_installed_physical_callback_continuity_silent() {
        let settings_path = std::env::var_os("DAW_TEST_AUDIO_SETTINGS")
            .expect("Set DAW_TEST_AUDIO_SETTINGS to isolated ASIO or WASAPI settings JSON");
        let settings_bytes = std::fs::read(&settings_path).unwrap();
        let settings: AudioSettings = serde_json::from_slice(&settings_bytes).unwrap();
        let directory = tempfile::tempdir().unwrap();
        let mut original = Project::new();
        original.name = "Isolated accompaniment callback probe".into();
        original.bpm = 30.0;
        original.master_gain = 0.7;
        original.add_track(TrackKind::Midi);
        original
            .sections
            .push(crate::model::SongSection::new("Quiet", 0.0, 1.0));
        original
            .sections
            .push(crate::model::SongSection::new("Lift", 1.0, 1.0));
        original.sections[1].design.energy = 0.8;
        original.sections[1].design.drum_activity = 0.8;
        let source = serde_json::to_vec(&original).unwrap();
        let generated = crate::accompaniment::generate(&original, &Default::default()).unwrap();
        let project = crate::accompaniment::preview_project(&original, &generated).unwrap();
        drop(
            NativePreview::prepare(
                Uuid::new_v4(),
                &project,
                directory.path(),
                0.0,
                2.0,
                settings.sample_rate,
            )
            .unwrap(),
        );
        let engine = Engine::new(settings).unwrap();
        // The initial engine is empty; publish silence before any native notes
        // are queued. Meters still measure DSP before this physical-output mute.
        engine
            .shared
            .validation_silent
            .store(true, Ordering::SeqCst);
        engine.update_project(&original, directory.path());
        engine.seek(7.0);
        engine.pause();
        engine.flush().unwrap();
        // pause() uses the current callback checkpoint; set the known stopped
        // position after that command has completed.
        engine.seek(7.0);
        engine.flush().unwrap();
        thread::sleep(Duration::from_millis(400));
        let before = engine.status();
        let before_frames = engine.shared.output_frames_consumed.load(Ordering::Relaxed);
        assert_eq!(before.output_peak, 0.0);
        let request = Uuid::new_v4();
        engine
            .preview_native(request, &project, directory.path(), 0.0, 2.0)
            .unwrap();
        let started = std::time::Instant::now();
        let mut maximum_peak = 0.0_f32;
        let mut observed_playing = false;
        let mut completed = 0usize;
        let mut messages = Vec::new();
        while completed == 0 {
            let status = engine.status();
            assert!(!status.recording);
            assert!(status.output_peak.is_finite());
            maximum_peak = maximum_peak.max(status.output_peak);
            observed_playing |= status.playing;
            for event in engine.events.try_iter() {
                match event {
                    EngineEvent::PreviewFinished { request: finished } if finished == request => {
                        completed += 1
                    }
                    EngineEvent::Message(message) => messages.push(message),
                    _ => {}
                }
            }
            assert!(
                started.elapsed() < Duration::from_secs(8),
                "Native audition did not complete"
            );
            thread::sleep(Duration::from_millis(10));
        }
        thread::sleep(Duration::from_millis(100));
        assert!(!engine.status().playing);
        assert_eq!(engine.status().output_peak, 0.0);
        engine.stop_native_preview();
        engine.pause();
        engine.update_project(&original, directory.path());
        engine.seek(7.0);
        engine.flush().unwrap();
        thread::sleep(Duration::from_millis(300));
        let after = engine.status();
        for event in engine.events.try_iter() {
            match event {
                EngineEvent::PreviewFinished { request: finished } if finished == request => {
                    completed += 1
                }
                EngineEvent::Message(message) => messages.push(message),
                _ => {}
            }
        }
        let retained = engine
            .shared
            .monitor_project
            .lock()
            .unwrap()
            .clone()
            .unwrap();
        assert_eq!(serde_json::to_vec(&retained).unwrap(), source);
        assert_eq!(serde_json::to_vec(&original).unwrap(), source);
        assert_eq!(after.position_beats, 7.0);
        assert!(!after.playing && !after.recording);
        assert_eq!(after.output_peak, 0.0);
        let frames = engine
            .shared
            .output_frames_consumed
            .load(Ordering::Relaxed)
            .saturating_sub(before_frames);
        let underruns = after.underruns.saturating_sub(before.underruns);
        eprintln!(
            "{}",
            serde_json::json!({
                "fixture":"native_accompaniment_physical_callback_silent",
                "backend":format!("{:?}",engine.settings.backend), "observed_playing":observed_playing,
                "completion_events":completed, "underruns_delta":underruns,
                "output_frames":frames, "peak":maximum_peak, "project_unchanged":true,
                "original_checkpoint_restored":true, "hardware_output_silent":true,
                "input_routed":false, "plugins_loaded":false, "messages":messages,
            })
        );
        drop(engine);
        assert_eq!(std::fs::read(settings_path).unwrap(), settings_bytes);
        assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 0);
        assert!(maximum_peak > 1e-5 && maximum_peak < 1.0);
        assert!(observed_playing && frames > 48_000);
        assert_eq!(completed, 1);
        assert!(messages.is_empty());
        assert_eq!(underruns, 0);
    }
}
