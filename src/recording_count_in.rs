use super::*;

pub(super) struct PendingRecording {
    pub request: Uuid,
    pub track: Uuid,
    pub midi_tracks: Vec<Uuid>,
    pub original_caches: HashMap<Uuid, TrackRenderCache>,
}

impl App {
    pub(super) fn queue_recording(&mut self, track: Uuid) {
        self.queue_recording_from(track, None);
    }

    pub(super) fn queue_recording_from(&mut self, track: Uuid, start_override: Option<f64>) {
        if self.pending_recording.is_some()
            || self.audio_recording_batch.is_some()
            || !self.takes.is_empty()
            || self.engine.as_ref().is_some_and(|e| e.status().recording)
        {
            self.message = "Stop the current take or count-in first".into();
            return;
        }
        let Some(target) = self.ui.project.find_track(track) else {
            return;
        };
        if !target.armed {
            self.message = "Arm the track before recording".into();
            return;
        }
        let start = start_override.unwrap_or_else(|| self.position());
        let targets = self.midi_recording_targets();
        let audio_targets = self.audio_recording_targets();
        if targets.is_empty() && audio_targets.is_empty() {
            self.message = "Add drum pads before recording the rack".into();
            return;
        }
        if let Some(locked) = self
            .ui
            .project
            .tracks
            .iter()
            .filter(|t| targets.contains(&t.id))
            .find(|t| t.clips.iter().any(|c| c.locked && c.end_beat() > start))
        {
            self.message = format!(
                "Unlock future clips in {} before replacement recording",
                locked.name
            );
            return;
        }
        let Some(engine) = &self.engine else {
            self.message = "Configure an audio device before timed recording".into();
            return;
        };
        if !audio_targets.is_empty() && engine.input_name.is_none() {
            self.message = "Configure an audio input before recording".into();
            return;
        }
        let channels = engine.status().input_channels;
        if let Some(unavailable) = audio_targets
            .iter()
            .find(|target| !target.input_source.is_available(channels))
        {
            let name = self
                .ui
                .project
                .find_track(unavailable.track_id)
                .map(|track| track.name.as_str())
                .unwrap_or("Audio track");
            self.message =
                format!("Input source for {name} is unavailable on the selected device.");
            return;
        }
        if !audio_targets.is_empty()
            && let Err(error) = std::fs::create_dir_all(self.directory.join("assets/audio"))
        {
            self.message = error.to_string();
            return;
        }
        self.saved_loop = self.ui.project.loop_region.take();
        self.reset_live_notes();
        // Load frozen instruments before the clicks, rather than on the first
        // recorded beat. Cancellation restores their unchanged render caches.
        let original_caches = targets
            .iter()
            .filter_map(|id| {
                self.ui
                    .project
                    .find_track_mut(*id)
                    .and_then(|track| track.render_cache.take())
                    .map(|cache| (*id, cache))
            })
            .collect();
        self.sync();
        let request = Uuid::new_v4();
        let meter = self.ui.project.time_signature;
        let beats = f64::from(meter[0]) * 4.0 / f64::from(meter[1].max(1));
        let engine = self.engine.as_ref().unwrap();
        engine.stop();
        engine.seek(start);
        engine.set_midi_recording_tracks(&targets);
        let audio_ids = audio_targets
            .iter()
            .map(|target| target.track_id)
            .collect::<HashSet<_>>();
        let result = if audio_targets.is_empty() {
            engine.start_count_in(request, beats)
        } else {
            engine.start_recording_count_in_many(request, beats, audio_targets, start)
        };
        match result {
            Ok(()) => {
                if !audio_ids.is_empty() {
                    self.audio_recording_batch = Some(AudioRecordingBatch {
                        pending: audio_ids,
                        completed: Vec::new(),
                        failures: Vec::new(),
                        recording_offset_ms: self.settings.recording_offset_ms,
                    });
                    if self
                        .ui
                        .project
                        .find_track(track)
                        .is_some_and(|track| track.kind != TrackKind::Midi)
                    {
                        self.ui.prepare_audio_recording(track);
                    }
                }
                self.pending_recording = Some(PendingRecording {
                    request,
                    track,
                    midi_tracks: targets,
                    original_caches,
                });
                self.message = "Count-in · one bar · recording begins after the clicks".into();
            }
            Err(error) => {
                self.message = error;
                self.ui.project.loop_region = self.saved_loop.take();
                engine.set_midi_recording_tracks(&[]);
                self.sync_needed = true;
                self.restore_recording_caches(original_caches);
            }
        }
    }

    pub(super) fn complete_count_in(&mut self, request: Uuid, start: f64, at: Instant) {
        if !self
            .pending_recording
            .as_ref()
            .is_some_and(|pending| pending.request == request)
        {
            return;
        }
        let mut pending = self.pending_recording.take().unwrap();
        if !pending.midi_tracks.is_empty() {
            let focus = if pending.midi_tracks.contains(&pending.track) {
                pending.track
            } else {
                pending.midi_tracks[0]
            };
            self.begin_midi_takes(pending.midi_tracks, focus, start, at);
        }
        for (track, cache) in pending.original_caches.drain() {
            if let Some(take) = self.takes.get_mut(&track) {
                take.original_cache = Some(cache);
            } else {
                self.restore_recording_caches(HashMap::from([(track, cache)]));
            }
        }
        if self.takes.is_empty() && self.audio_recording_batch.is_none() {
            self.stop_recording();
            if let Some(engine) = &self.engine {
                engine.stop();
            }
        }
        if let Some(batch) = &self.audio_recording_batch {
            if self
                .ui
                .project
                .find_track(pending.track)
                .is_some_and(|track| track.kind != TrackKind::Midi)
            {
                self.ui.prepare_audio_recording(pending.track);
            }
            self.message = format!(
                "Recording {} audio and {} MIDI tracks from their armed sources.",
                batch.pending.len(),
                self.takes.len()
            );
        }
    }

    pub(super) fn fail_count_in(&mut self, request: Uuid, error: String) {
        if self
            .pending_recording
            .as_ref()
            .is_some_and(|pending| pending.request == request)
        {
            self.stop_recording();
            if let Some(engine) = &self.engine {
                engine.stop();
            }
            self.message = error;
        }
    }

    pub(super) fn restore_recording_caches(&mut self, caches: HashMap<Uuid, TrackRenderCache>) {
        let bpm = self.ui.project.bpm;
        let meter = self.ui.project.time_signature;
        let tempo_map = self.ui.project.tempo_map.clone();
        for (id, cache) in caches {
            if let Some(track) = self.ui.project.find_track_mut(id)
                && cache.signature
                    == model::render_signature_with_tempo(track, bpm, meter, &tempo_map)
            {
                track.render_cache = Some(cache);
                self.sync_needed = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{event, offline_app};

    #[test]
    #[ignore = "Requires a working stereo Windows audio input/output device"]
    fn native_count_in_records_both_audio_sources_and_midi_then_cancels_without_empty_clips() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        let settings = std::env::var_os("DAW_TEST_AUDIO_SETTINGS")
            .map(|path| serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap())
            .unwrap_or_default();
        app.engine = Some(Engine::new(settings).unwrap());
        assert!(app.engine.as_ref().unwrap().status().input_channels >= 2);
        let mic = app.ui.project.add_track(TrackKind::Audio);
        let guitar = app.ui.project.add_track(TrackKind::Audio);
        let midi = app.ui.project.add_track(TrackKind::Midi);
        let untouched = app.ui.project.add_track(TrackKind::Audio);
        for (id, source) in [
            (mic, AudioInputSource::Mono1),
            (guitar, AudioInputSource::Mono2),
        ] {
            let track = app.ui.project.find_track_mut(id).unwrap();
            track.audio_input = Some(source);
            track.armed = true;
            track.monitor = false;
        }
        app.ui.project.find_track_mut(midi).unwrap().armed = true;
        app.ui.project.loop_region = Some([4.0, 8.0]);
        app.sync();
        app.perform(UiAction::SetPlaybackStart(4.0));
        app.engine.as_ref().unwrap().flush().unwrap();
        app.perform(UiAction::StartRecording { track: mic });
        assert_eq!(app.audio_recording_batch.as_ref().unwrap().pending.len(), 2);
        assert!(app.takes.is_empty());
        let deadline = Instant::now() + Duration::from_secs(6);
        while app.pending_recording.is_some() {
            app.events();
            assert!(Instant::now() < deadline, "{}", app.message);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(app.takes.len(), 1);
        assert_eq!(app.takes[&midi].start, 4.0);
        let audible_start = app.takes[&midi].started_at;
        while Instant::now() < audible_start {
            std::thread::sleep(Duration::from_millis(1));
        }
        app.route_midi_events(vec![event(MidiMessage::NoteOn {
            channel: 0,
            pitch: 60,
            velocity: 0.7,
        })]);
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            let status = app.engine.as_ref().unwrap().status();
            if status.recording_previews.len() == 2
                && status
                    .recording_previews
                    .iter()
                    .all(|take| take.frames >= 2048)
            {
                assert!(
                    status
                        .recording_previews
                        .iter()
                        .all(|take| take.start_beat == 4.0)
                );
                break;
            }
            assert!(
                Instant::now() < deadline,
                "Both recording previews must grow"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        app.route_midi_events(vec![event(MidiMessage::NoteOff {
            channel: 0,
            pitch: 60,
        })]);
        app.perform(UiAction::Stop);
        app.engine.as_ref().unwrap().flush().unwrap();
        app.events();
        assert!(app.audio_recording_batch.is_none());
        let mut frame_counts = Vec::new();
        for id in [mic, guitar] {
            let track = app.ui.project.find_track(id).unwrap();
            assert_eq!(track.clips.len(), 1);
            assert_eq!(track.clips[0].start_beat, 4.0);
            let ClipContent::Audio { path, .. } = &track.clips[0].content else {
                panic!("Expected recorded audio");
            };
            let reader = hound::WavReader::open(directory.path().join(path)).unwrap();
            assert_eq!(reader.spec().channels, 1);
            frame_counts.push(reader.duration());
        }
        assert!(frame_counts[0] >= 2048);
        assert_eq!(frame_counts[0], frame_counts[1]);
        assert_eq!(app.ui.project.find_track(midi).unwrap().clips.len(), 1);
        assert!(
            app.ui
                .project
                .find_track(untouched)
                .unwrap()
                .clips
                .is_empty()
        );
        assert_eq!(app.ui.project.loop_region, Some([4.0, 8.0]));
        app.perform(UiAction::StartRecording { track: guitar });
        assert!(app.pending_recording.is_some());
        app.perform(UiAction::Stop);
        app.engine.as_ref().unwrap().flush().unwrap();
        app.events();
        assert!(app.pending_recording.is_none() && app.audio_recording_batch.is_none());
        for id in [mic, guitar, midi] {
            assert_eq!(app.ui.project.find_track(id).unwrap().clips.len(), 1);
        }
        assert_eq!(
            app.ui.project.find_track(guitar).unwrap().audio_input,
            Some(AudioInputSource::Mono2)
        );
    }

    #[test]
    #[ignore = "Requires a working Windows audio output device"]
    fn native_midi_count_in_runs_one_bar_records_then_restores_loop_and_can_cancel() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        app.engine = Some(Engine::new(AudioSettings::default()).unwrap());
        let track = app.ui.project.add_track(TrackKind::Midi);
        app.ui.project.find_track_mut(track).unwrap().armed = true;
        app.ui.selected_track = Some(track);
        app.ui.project.loop_region = Some([4.0, 8.0]);
        app.sync();
        app.perform(UiAction::SetPlaybackStart(4.0));
        app.engine.as_ref().unwrap().flush().unwrap();
        let requested_at = Instant::now();
        app.perform(UiAction::StartRecording { track });
        assert!(app.pending_recording.is_some() && app.takes.is_empty());
        while app.pending_recording.is_some() {
            app.events();
            assert!(
                requested_at.elapsed() < Duration::from_secs(5),
                "Count-in never completed: {}",
                app.message
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        let audible_start = app.takes[&track].started_at;
        let duration = audible_start.duration_since(requested_at).as_secs_f64();
        assert!(
            (1.9..3.0).contains(&duration),
            "4/4 at 120 BPM should count two seconds, got {duration}"
        );
        while Instant::now() < audible_start {
            std::thread::sleep(Duration::from_millis(1));
        }
        app.route_midi_events(vec![event(MidiMessage::NoteOn {
            channel: 0,
            pitch: 60,
            velocity: 0.7,
        })]);
        std::thread::sleep(Duration::from_millis(25));
        app.route_midi_events(vec![event(MidiMessage::NoteOff {
            channel: 0,
            pitch: 60,
        })]);
        app.perform(UiAction::Stop);
        let recorded = &app.ui.project.find_track(track).unwrap().clips[0];
        assert_eq!(recorded.start_beat, 4.0);
        assert_eq!(recorded.effective_notes()[0].pitch, 60);
        assert!(recorded.effective_notes()[0].start_beat < 0.25);
        assert_eq!(app.ui.project.loop_region, Some([4.0, 8.0]));
        app.perform(UiAction::StartRecording { track });
        assert!(app.pending_recording.is_some());
        app.perform(UiAction::Stop);
        app.engine.as_ref().unwrap().flush().unwrap();
        app.events();
        assert!(app.pending_recording.is_none() && app.takes.is_empty());
        assert_eq!(app.ui.project.find_track(track).unwrap().clips.len(), 1);
        assert_eq!(app.ui.project.loop_region, Some([4.0, 8.0]));
    }
}
