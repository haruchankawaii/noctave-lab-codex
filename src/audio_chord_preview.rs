//! A temporary native audition bus. It never owns or edits a project track.
//! Prepared on the caller thread, then scheduled by the device sample clock.

use super::{BLOCK, NativeSynth, PluginNoteEvent};
use crate::synth::{SynthPreset, Waveform};

const MAX_CHORDS: usize = 16;
const MAX_NOTES: usize = 6;
const BUS_GAIN: f32 = 0.15;
const VELOCITY: f32 = 0.78;

#[derive(Clone, Copy)]
struct ChordPath {
    notes: [[u8; MAX_NOTES]; MAX_CHORDS],
    counts: [usize; MAX_CHORDS],
    count: usize,
}

impl ChordPath {
    fn validate(chords: &[Vec<u8>]) -> Result<Self, String> {
        if chords.is_empty() || chords.len() > MAX_CHORDS {
            return Err("Choose between one and 16 chords to audition".into());
        }
        let mut path = Self {
            notes: [[0; MAX_NOTES]; MAX_CHORDS],
            counts: [0; MAX_CHORDS],
            count: chords.len(),
        };
        for (index, notes) in chords.iter().enumerate() {
            if !(2..=MAX_NOTES).contains(&notes.len()) {
                return Err("Each chord needs between two and six distinct notes".into());
            }
            if notes.iter().any(|pitch| !(48..=84).contains(pitch)) {
                return Err("Chord audition pitches must be between MIDI 48 and 84".into());
            }
            let mut sorted = [0; MAX_NOTES];
            sorted[..notes.len()].copy_from_slice(notes);
            sorted[..notes.len()].sort_unstable();
            if sorted[..notes.len()]
                .windows(2)
                .any(|pair| pair[0] == pair[1])
            {
                return Err("Chord audition notes must be distinct".into());
            }
            path.notes[index] = sorted;
            path.counts[index] = notes.len();
        }
        Ok(path)
    }
}

pub(super) struct ChordPreview {
    synth: Box<NativeSynth>,
    fading: Option<(Box<NativeSynth>, usize)>,
    path: ChordPath,
    index: usize,
    elapsed: usize,
    hold_frames: usize,
    slot_frames: usize,
    fade_frames: usize,
    stop_remaining: Option<usize>,
}

impl ChordPreview {
    /// Construction stays off the render worker. First use can initialize
    /// shared wavetable data, and must not interrupt the backing audio queue.
    pub(super) fn prepare(chords: &[Vec<u8>], rate: u32) -> Result<Box<Self>, String> {
        let path = ChordPath::validate(chords)?;
        let mut settings = SynthPreset::WarmKeys.settings();
        settings.preset = None;
        settings.osc1.waveform = Waveform::Triangle;
        settings.osc1.morph = 0.0;
        settings.osc1.semitones = 0;
        settings.osc1.detune_cents = 0.0;
        settings.osc2.waveform = Waveform::Sine;
        settings.osc2.semitones = 0;
        settings.osc2.detune_cents = 0.0;
        settings.osc2.level = 0.15;
        settings.sub_level = 0.0;
        settings.noise_level = 0.0;
        settings.amp.release_ms = 220.0;
        settings.output_db = -6.0;
        let rate = rate.clamp(8000, 384000) as usize;
        Ok(Box::new(Self {
            synth: Box::new(NativeSynth::new(&settings, rate as u32)),
            fading: None,
            path,
            index: 0,
            elapsed: 0,
            hold_frames: rate * 850 / 1000,
            slot_frames: rate * 1100 / 1000,
            fade_frames: (rate * 5 / 1000).max(1),
            stop_remaining: None,
        }))
    }

    pub(super) fn active_index(&self) -> Option<usize> {
        (self.index < self.path.count && self.stop_remaining.is_none()).then_some(self.index)
    }

    pub(super) fn is_active(&self) -> bool {
        self.index < self.path.count || self.fading.is_some()
    }

    pub(super) fn replace_previous(&mut self, mut previous: Self) {
        if previous.index < previous.path.count {
            // The replaced chord gets only a five millisecond exit. Its
            // normal release cannot overlap the next inspiration chord.
            previous.fading.take();
            self.fading = Some((previous.synth, self.fade_frames));
        }
    }

    pub(super) fn stop(&mut self) {
        if self.index < self.path.count && self.stop_remaining.is_none() {
            self.stop_remaining = Some(self.fade_frames);
        }
    }

    pub(super) fn panic(&mut self) {
        self.synth.panic();
        self.fading = None;
        self.index = self.path.count;
        self.elapsed = 0;
        self.stop_remaining = None;
    }

    /// Add the bus after creative project processing. Its volume follows the
    /// project master, while track solo, arming, effects and transport stay intact.
    pub(super) fn mix(&mut self, output: &mut [[f32; 2]], master_gain: f32) {
        if !self.is_active() {
            return;
        }
        let gain = if master_gain.is_finite() {
            BUS_GAIN * master_gain.clamp(0.0, 2.0)
        } else {
            0.0
        };
        for output in output.chunks_mut(BLOCK) {
            if !self.is_active() {
                break;
            }
            let mut left = [0.0; BLOCK];
            let mut right = [0.0; BLOCK];
            let mut offset = 0;
            while offset < output.len() && self.index < self.path.count {
                let note_event = PluginNoteEvent {
                    note: 0,
                    velocity: VELOCITY,
                    on: self.elapsed == 0,
                    offset: 0,
                };
                let mut events = [(note_event, 0); MAX_NOTES];
                let event_count = if self.elapsed == 0 || self.elapsed == self.hold_frames {
                    self.path.counts[self.index]
                } else {
                    0
                };
                for (event_index, (event, id)) in events.iter_mut().enumerate().take(event_count) {
                    event.note = self.path.notes[self.index][event_index];
                    *id = event.note as i32;
                }
                let next_boundary = if self.elapsed < self.hold_frames {
                    self.hold_frames
                } else {
                    self.slot_frames
                };
                let frames = (next_boundary - self.elapsed).min(output.len() - offset);
                self.synth.process(
                    &mut left[offset..offset + frames],
                    &mut right[offset..offset + frames],
                    &events[..event_count],
                );
                offset += frames;
                self.elapsed += frames;
                if self.elapsed == self.slot_frames {
                    // Exact sample-clock endpoint also clears DC/filter tails.
                    self.synth.panic();
                    self.elapsed = 0;
                    self.index += 1;
                }
            }
            let mut old_left = [0.0; BLOCK];
            let mut old_right = [0.0; BLOCK];
            if let Some((synth, remaining)) = &mut self.fading {
                let frames = (*remaining).min(output.len());
                synth.process(&mut old_left[..frames], &mut old_right[..frames], &[]);
                for index in 0..frames {
                    let envelope = *remaining as f32 / self.fade_frames as f32;
                    old_left[index] *= envelope;
                    old_right[index] *= envelope;
                    *remaining -= 1;
                }
                if *remaining == 0 {
                    self.fading = None;
                }
            }
            for (index, frame) in output.iter_mut().enumerate() {
                let envelope = self
                    .stop_remaining
                    .map_or(1.0, |remaining| remaining as f32 / self.fade_frames as f32);
                if gain > 0.0 {
                    frame[0] += (left[index] * envelope + old_left[index]) * gain;
                    frame[1] += (right[index] * envelope + old_right[index]) * gain;
                }
                if let Some(remaining) = &mut self.stop_remaining {
                    *remaining = remaining.saturating_sub(1);
                }
            }
            if self.stop_remaining == Some(0) {
                self.panic();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chord() -> Vec<Vec<u8>> {
        vec![vec![60, 64, 67]]
    }

    fn render(preview: &mut ChordPreview, frames: usize) -> Vec<[f32; 2]> {
        let mut output = vec![[0.0; 2]; frames];
        preview.mix(&mut output, 1.0);
        output
    }

    fn peak(output: &[[f32; 2]]) -> f32 {
        output
            .iter()
            .flatten()
            .map(|sample| sample.abs())
            .fold(0.0, f32::max)
    }

    #[test]
    fn chord_map_requests_are_bounded_distinct_and_registered() {
        for path in [
            vec![],
            vec![vec![]],
            vec![vec![60]],
            vec![vec![60, 60]],
            vec![vec![47, 60]],
            vec![vec![60, 85]],
            vec![vec![60, 61, 62, 63, 64, 65, 66]],
            vec![vec![60, 64, 67]; 17],
        ] {
            assert!(ChordPreview::prepare(&path, 48000).is_err());
        }
        assert!(ChordPreview::prepare(&[vec![84, 48, 64]], 48000).is_ok());
    }

    #[test]
    fn chord_map_audition_is_finite_registered_and_has_a_bounded_endpoint() {
        for rate in [44100, 48000, 96000] {
            let mut preview = ChordPreview::prepare(&chord(), rate).unwrap();
            let output = render(&mut preview, rate as usize * 2);
            assert!(output.iter().flatten().all(|sample| sample.is_finite()));
            assert!(peak(&output) > 0.01 && peak(&output) < 0.3);
            assert_eq!(peak(&output[rate as usize * 1100 / 1000..]), 0.0);
            assert_eq!(preview.active_index(), None);
            assert!(!preview.is_active());
            // Fundamental energy at the requested C4/E4/G4 dominates the
            // corresponding suboctaves; no MIDI octave folding is applied.
            let segment = &output[rate as usize / 10..rate as usize * 6 / 10];
            let energy = |hz: f64| {
                let mut cosine = 0.0;
                let mut sine = 0.0;
                for (index, frame) in segment.iter().enumerate() {
                    let phase = std::f64::consts::TAU * hz * index as f64 / rate as f64;
                    let sample = f64::from(frame[0] + frame[1]);
                    cosine += sample * phase.cos();
                    sine += sample * phase.sin();
                }
                cosine * cosine + sine * sine
            };
            for pitch in [60, 64, 67] {
                let hz = 440.0 * 2.0_f64.powf((pitch as f64 - 69.0) / 12.0);
                assert!(
                    energy(hz) > energy(hz / 2.0) * 30.0,
                    "pitch {pitch} at {rate}"
                );
            }
        }
    }

    #[test]
    fn chord_map_sample_clock_survives_uneven_blocks_and_repeated_chords() {
        let path = std::array::from_fn::<_, 3, _>(|_| vec![60, 64, 67]);
        let mut whole = ChordPreview::prepare(&path, 48000).unwrap();
        let mut blocks = ChordPreview::prepare(&path, 48000).unwrap();
        let expected = render(&mut whole, 48000 * 4);
        let mut actual = Vec::new();
        let sizes = [3, 119, 7, 128, 63, 256, 1];
        let mut turn = 0;
        while actual.len() < expected.len() {
            let size = sizes[turn % sizes.len()].min(expected.len() - actual.len());
            actual.extend(render(&mut blocks, size));
            turn += 1;
        }
        assert_eq!(actual, expected);
        let slot = 48000 * 1100 / 1000;
        assert_eq!(&expected[..slot], &expected[slot..slot * 2]);
        assert_eq!(&expected[..slot], &expected[slot * 2..slot * 3]);
    }

    #[test]
    fn chord_map_replacement_and_close_clear_only_owned_voices() {
        let mut previous = ChordPreview::prepare(&chord(), 48000).unwrap();
        render(&mut previous, 12000);
        let mut replacement = ChordPreview::prepare(&[vec![62, 65, 69]], 48000).unwrap();
        replacement.replace_previous(*previous);
        render(&mut replacement, 240);
        assert!(replacement.fading.is_none());
        assert_eq!(replacement.synth.active_voice_count(), 3);
        replacement.stop();
        assert_eq!(replacement.active_index(), None);
        let tail = render(&mut replacement, 512);
        assert_eq!(peak(&tail[240..]), 0.0);
        assert_eq!(replacement.synth.active_voice_count(), 0);
        assert_eq!(peak(&render(&mut replacement, 512)), 0.0);
    }

    #[test]
    fn chord_map_master_mute_and_idle_leave_backing_audio_untouched() {
        let mut preview = ChordPreview::prepare(&chord(), 48000).unwrap();
        let backing = vec![[1.2, -1.3]; 512];
        let mut muted = backing.clone();
        preview.mix(&mut muted, 0.0);
        assert_eq!(muted, backing);
        preview.panic();
        let mut idle = backing.clone();
        preview.mix(&mut idle, 1.0);
        assert_eq!(idle, backing);
    }

    #[test]
    fn chord_map_repeated_replacement_and_stop_have_no_stuck_release() {
        let mut preview = ChordPreview::prepare(&chord(), 48000).unwrap();
        for turn in 0..40 {
            let mut replacement =
                ChordPreview::prepare(&[vec![60 + turn % 5, 66, 72]], 48000).unwrap();
            replacement.replace_previous(*preview);
            preview = replacement;
            assert!(
                render(&mut preview, 97)
                    .iter()
                    .flatten()
                    .all(|sample| sample.is_finite())
            );
        }
        preview.stop();
        preview.stop();
        render(&mut preview, 512);
        assert!(!preview.is_active());
        assert_eq!(preview.synth.active_voice_count(), 0);
        assert_eq!(peak(&render(&mut preview, 1024)), 0.0);
    }

    struct WorkerHarness {
        commands: super::super::Sender<super::super::Command>,
        events: super::super::Receiver<super::super::EngineEvent>,
        shared: std::sync::Arc<super::super::Shared>,
        consumer: rtrb::Consumer<[f32; 2]>,
        thread: Option<std::thread::JoinHandle<()>>,
    }

    impl WorkerHarness {
        fn new() -> Self {
            use super::super::*;
            let shared = Arc::new(Shared::default());
            shared.running.store(true, Ordering::Relaxed);
            shared
                .output_engine_period
                .store(BLOCK as u32, Ordering::Relaxed);
            shared.output_buffer_periods.store(1, Ordering::Relaxed);
            let (commands, receiver) = unbounded();
            let (events, event_receiver) = unbounded();
            let (mut producer, consumer) = RingBuffer::new(BLOCK);
            let (_capture, input) = RingBuffer::new(BLOCK);
            let worker_shared = shared.clone();
            let thread = thread::spawn(move || {
                render_worker(receiver, events, worker_shared, &mut producer, input, 48000);
            });
            Self {
                commands,
                events: event_receiver,
                shared,
                consumer,
                thread: Some(thread),
            }
        }

        fn barrier(&self) {
            let (done, completion) = crossbeam_channel::bounded(1);
            self.commands
                .send(super::super::Command::Barrier(done))
                .unwrap();
            completion
                .recv_timeout(std::time::Duration::from_secs(3))
                .unwrap();
        }

        fn block(&mut self) -> Vec<[f32; 2]> {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
            let mut output = Vec::new();
            while output.len() < BLOCK && std::time::Instant::now() < deadline {
                if let Ok(frame) = self.consumer.pop() {
                    output.push(frame);
                } else {
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
            }
            assert_eq!(output.len(), BLOCK);
            output
        }
    }

    impl Drop for WorkerHarness {
        fn drop(&mut self) {
            let _ = self.commands.send(super::super::Command::Shutdown);
            if let Some(thread) = self.thread.take() {
                assert!(super::super::finish_worker(
                    thread,
                    std::time::Duration::from_secs(2)
                ));
            }
        }
    }

    #[test]
    fn chord_map_device_worker_sounds_while_stopped_without_editing_project_or_transport() {
        use super::super::*;
        let mut worker = WorkerHarness::new();
        let mut project = Project::new();
        project.master_gain = 0.7;
        project.add_track(TrackKind::Midi);
        let source = serde_json::to_vec(&project).unwrap();
        worker
            .commands
            .send(Command::Project(project.clone(), PathBuf::from("."), 0))
            .unwrap();
        worker.commands.send(Command::Seek(7.0)).unwrap();
        worker.barrier();
        assert_eq!(peak(&worker.block()), 0.0);
        worker
            .commands
            .send(Command::ChordMapPreview(
                ChordPreview::prepare(&chord(), 48000).unwrap(),
            ))
            .unwrap();
        worker.barrier();
        let mut output = Vec::new();
        for _ in 0..8 {
            output.extend(worker.block());
        }
        assert!(peak(&output) > 0.01);
        assert!(!worker.shared.playing.load(Ordering::Relaxed));
        assert!(!worker.shared.recording.load(Ordering::Relaxed));
        assert_eq!(
            f64::from_bits(worker.shared.position.load(Ordering::Relaxed)),
            7.0
        );
        assert_eq!(
            worker
                .shared
                .chord_map_preview_index
                .load(Ordering::Relaxed),
            1
        );
        assert_eq!(serde_json::to_vec(&project).unwrap(), source);
        worker.commands.send(Command::StopChordMapPreview).unwrap();
        worker.barrier();
        for _ in 0..4 {
            worker.block();
        }
        assert_eq!(peak(&worker.block()), 0.0);
        assert_eq!(
            worker
                .shared
                .chord_map_preview_index
                .load(Ordering::Relaxed),
            0
        );
        assert!(
            worker
                .events
                .try_iter()
                .all(|event| !matches!(event, EngineEvent::Message(_)))
        );
    }

    #[test]
    fn chord_map_worker_count_in_blocks_preview_and_panic_clears_it_without_stopping_song() {
        use super::super::*;
        let mut worker = WorkerHarness::new();
        worker
            .commands
            .send(Command::CountIn(Uuid::new_v4(), 4.0))
            .unwrap();
        worker
            .commands
            .send(Command::ChordMapPreview(
                ChordPreview::prepare(&chord(), 48000).unwrap(),
            ))
            .unwrap();
        worker.barrier();
        assert_eq!(
            worker
                .shared
                .chord_map_preview_index
                .load(Ordering::Relaxed),
            0
        );
        assert!(worker.events.try_iter().any(|event| matches!(event, EngineEvent::Message(message) if message.contains("Finish recording"))));
        worker.commands.send(Command::Stop).unwrap();
        worker.commands.send(Command::Play).unwrap();
        worker
            .commands
            .send(Command::ChordMapPreview(
                ChordPreview::prepare(&chord(), 48000).unwrap(),
            ))
            .unwrap();
        worker.barrier();
        for _ in 0..4 {
            worker.block();
        }
        assert_eq!(
            worker
                .shared
                .chord_map_preview_index
                .load(Ordering::Relaxed),
            1
        );
        worker.commands.send(Command::Panic).unwrap();
        worker.barrier();
        assert_eq!(
            worker
                .shared
                .chord_map_preview_index
                .load(Ordering::Relaxed),
            0
        );
        assert!(worker.shared.playing.load(Ordering::Relaxed));
        for _ in 0..3 {
            worker.block();
        }
        assert_eq!(peak(&worker.block()), 0.0);
    }

    #[test]
    fn chord_map_worker_midi_capture_stops_owned_sound_and_rejects_new_preview() {
        use super::super::*;
        let mut worker = WorkerHarness::new();
        let mut project = Project::new();
        let track = project.add_track(TrackKind::Midi);
        worker
            .commands
            .send(Command::Project(project, PathBuf::from("."), 0))
            .unwrap();
        worker
            .commands
            .send(Command::ChordMapPreview(
                ChordPreview::prepare(&chord(), 48000).unwrap(),
            ))
            .unwrap();
        worker.barrier();
        assert!(peak(&worker.block()) > 0.0);
        worker
            .commands
            .send(Command::MidiRecordingTracks(HashSet::from([track])))
            .unwrap();
        worker
            .commands
            .send(Command::ChordMapPreview(
                ChordPreview::prepare(&chord(), 48000).unwrap(),
            ))
            .unwrap();
        worker.barrier();
        for _ in 0..4 {
            worker.block();
        }
        assert_eq!(peak(&worker.block()), 0.0);
        assert_eq!(
            worker
                .shared
                .chord_map_preview_index
                .load(Ordering::Relaxed),
            0
        );
        assert!(worker.events.try_iter().any(|event| matches!(event,
            EngineEvent::Message(message) if message.contains("Finish recording"))));
        worker
            .commands
            .send(Command::MidiRecordingTracks(HashSet::new()))
            .unwrap();
        worker
            .commands
            .send(Command::ChordMapPreview(
                ChordPreview::prepare(&chord(), 48000).unwrap(),
            ))
            .unwrap();
        worker.barrier();
        assert!(peak(&worker.block()) > 0.0);
    }

    #[test]
    #[cfg(feature = "ui-screenshot")]
    #[ignore = "Requires isolated DAW_TEST_AUDIO_SETTINGS; opens physical output silently, no input routing, plug-ins or preference writes"]
    fn chord_map_installed_physical_callback_continuity_silent() {
        use super::super::*;
        let settings_path = std::env::var_os("DAW_TEST_AUDIO_SETTINGS")
            .expect("Set DAW_TEST_AUDIO_SETTINGS to isolated ASIO or WASAPI settings JSON");
        let settings_bytes = std::fs::read(&settings_path).unwrap();
        let settings: AudioSettings = serde_json::from_slice(&settings_bytes).unwrap();
        let directory = tempfile::tempdir().unwrap();
        let mut project = Project::new();
        project.name = "Isolated native chord inspiration probe".into();
        project.master_gain = 0.7;
        project.add_track(TrackKind::Midi);
        let source = serde_json::to_vec(&project).unwrap();
        let path = [vec![60, 64, 67], vec![57, 60, 64], vec![55, 59, 62, 65]];
        // Prewarm static native tables before measuring callback continuity.
        drop(ChordPreview::prepare(&path, settings.sample_rate).unwrap());
        let engine = Engine::new(settings).unwrap();
        // The empty engine has no sound before this store; all subsequent
        // physical output is muted after its premute DSP meter measurement.
        engine
            .shared
            .validation_silent
            .store(true, Ordering::SeqCst);
        engine.update_project(&project, directory.path());
        engine.flush().unwrap();
        thread::sleep(Duration::from_millis(400));
        let before = engine.status();
        let before_frames = engine.shared.output_frames_consumed.load(Ordering::Relaxed);
        assert_eq!(before.output_peak, 0.0);
        engine.audition_chord_map_path(&path).unwrap();
        let started = std::time::Instant::now();
        let mut observed = [false; 3];
        let mut maximum_peak = 0.0_f32;
        loop {
            let status = engine.status();
            assert!(!status.playing && !status.recording);
            assert_eq!(status.position_beats, 0.0);
            assert!(status.output_peak.is_finite());
            maximum_peak = maximum_peak.max(status.output_peak);
            if let Some(index) = status.chord_map_preview_index {
                assert!(index < observed.len());
                observed[index] = true;
            }
            if observed.iter().all(|seen| *seen) && status.chord_map_preview_index.is_none() {
                break;
            }
            assert!(
                started.elapsed() < Duration::from_secs(6),
                "Path did not complete"
            );
            thread::sleep(Duration::from_millis(10));
        }
        for _ in 0..6 {
            engine.audition_chord_map_path(&path).unwrap();
            thread::sleep(Duration::from_millis(45));
            engine.audition_chord_map(&[62, 65, 69]).unwrap();
            thread::sleep(Duration::from_millis(25));
        }
        engine.stop_chord_map_audition();
        engine.stop_chord_map_audition();
        engine.flush().unwrap();
        thread::sleep(Duration::from_millis(300));
        let after = engine.status();
        assert_eq!(after.chord_map_preview_index, None);
        assert_eq!(after.output_peak, 0.0);
        assert!(!after.playing && !after.recording);
        assert_eq!(after.position_beats, 0.0);
        let retained = engine
            .shared
            .monitor_project
            .lock()
            .unwrap()
            .clone()
            .unwrap();
        assert_eq!(serde_json::to_vec(&retained).unwrap(), source);
        let frames = engine
            .shared
            .output_frames_consumed
            .load(Ordering::Relaxed)
            .saturating_sub(before_frames);
        let underruns = after.underruns.saturating_sub(before.underruns);
        let messages: Vec<_> = engine
            .events
            .try_iter()
            .filter_map(|event| {
                if let EngineEvent::Message(message) = event {
                    Some(message)
                } else {
                    None
                }
            })
            .collect();
        eprintln!(
            "{}",
            serde_json::json!({
                "fixture": "chord_map_native_physical_callback_silent",
                "backend": format!("{:?}", engine.settings.backend),
                "observed_path_indices": [0, 1, 2],
                "underruns_delta": underruns,
                "output_frames": frames,
                "peak": maximum_peak,
                "project_unchanged": true,
                "transport_stopped": true,
                "hardware_output_silent": true,
                "input_routed": false,
                "plugins_loaded": false,
                "messages": messages,
            })
        );
        drop(engine);
        assert_eq!(std::fs::read(settings_path).unwrap(), settings_bytes);
        assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 0);
        assert!(maximum_peak > 1e-5 && maximum_peak < 0.3);
        assert!(frames > 48000);
        assert!(messages.is_empty());
        assert_eq!(underruns, 0);
    }
}
