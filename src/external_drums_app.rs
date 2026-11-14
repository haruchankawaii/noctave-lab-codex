//! State-safe application transactions for external MT drum pads.
use super::*;
use noctave_lab::external_drum_rack::{self as rack, PadPreset};
use noctave_lab::model::Track;

#[derive(Clone, Copy)]
pub(super) enum DrumRackOperation {
    Create,
    Add(u8),
    Rebuild,
    Preset(PadPreset),
}
pub(super) struct DrumRackRequest {
    project: Uuid,
    source: Uuid,
    path: String,
    class_id: String,
    operation: DrumRackOperation,
}

pub(super) fn rack_source_covers_pad(project: &Project, source: &Track, pad: Uuid) -> bool {
    rack::is_mt_track(source)
        && source
            .external_drum_rack
            .as_ref()
            .is_some_and(|rack_state| {
                rack_state.enabled
                    && rack_state.bindings.iter().any(|binding| {
                        binding.track_id == pad
                            && rack::owned_pad(project, source.id, binding).is_some()
                    })
            })
}

pub(super) fn shared_kit_for_lane(project: &Project, lane: Uuid) -> Option<Uuid> {
    let marker = project.find_track(lane)?.external_drum_pad?;
    let source = project.find_track(marker.source_track)?;
    let state = source.external_drum_rack.as_ref()?;
    (state.enabled && state.shared_instance && rack_source_covers_pad(project, source, lane))
        .then_some(source.id)
}

/// Arm the rack source as a group, but store its new takes on the audible pads.
/// The retained source arrangement remains an archive for explicit rebuilds.
pub(super) fn recording_targets_for_track(project: &Project, id: Uuid) -> Vec<Uuid> {
    let Some(track) = project.find_track(id) else {
        return Vec::new();
    };
    if rack::is_mt_track(track)
        && let Some(state) = track
            .external_drum_rack
            .as_ref()
            .filter(|state| state.enabled)
    {
        return state
            .bindings
            .iter()
            .filter_map(|binding| rack::owned_pad(project, id, binding).map(|pad| pad.id))
            .collect();
    }
    vec![id]
}

pub(super) fn capture_route(project: &Project, id: Uuid, pitch: u8) -> Option<(Uuid, u8)> {
    let track = project.find_track(id)?;
    if rack::is_mt_track(track)
        && let Some(state) = track
            .external_drum_rack
            .as_ref()
            .filter(|state| state.enabled)
    {
        let binding = state
            .bindings
            .iter()
            .find(|binding| binding.input_note == pitch)?;
        return rack::owned_pad(project, id, binding).map(|pad| (pad.id, binding.output_note));
    }
    if let Some(pad) = track.external_drum_pad
        && let Some(source) = project
            .find_track(pad.source_track)
            .filter(|source| rack::is_mt_track(source))
        && let Some(state) = source
            .external_drum_rack
            .as_ref()
            .filter(|state| state.enabled)
    {
        let binding = state.bindings.iter().find(|binding| {
            binding.track_id == id
                && binding.input_note == pitch
                && rack::owned_pad(project, source.id, binding).is_some()
        });
        if let Some(binding) = binding {
            return Some((id, binding.output_note));
        }
    }
    Some((id, pitch))
}

impl App {
    pub(super) fn has_held_instrument_voice(&self, track: Uuid) -> bool {
        let instrument = shared_kit_for_lane(&self.ui.project, track).unwrap_or(track);
        self.live_notes.held.keys().any(|(id, _, _)| {
            shared_kit_for_lane(&self.ui.project, *id).unwrap_or(*id) == instrument
        })
    }

    fn drum_rack_busy(&self) -> bool {
        self.composition_recording()
            || self.export_running
            || self.snapshot.is_some()
            || !self.freezing.is_empty()
            || self.closing
            || self.close_request.is_some()
            || self.audio_restart.is_some()
            || self.idea_preview.is_some()
            || self.analysis_jobs.pending()
            || self.harmony_jobs.pending()
            || self.bass_jobs.pending()
            || self.rhythm_jobs.pending()
            || self.mix_jobs.pending()
            || self.auto_mix_jobs.pending()
            || self.master_jobs.pending()
            || self
                .engine
                .as_ref()
                .is_some_and(|engine| engine.status().playing)
    }

    pub(super) fn request_drum_rack(&mut self, source: Uuid, operation: DrumRackOperation) {
        if self.drum_rack_busy() {
            self.message =
                "Stop playback and finish recording/renders before changing the drum rack".into();
            return;
        }
        let Some(track) = self
            .ui
            .project
            .find_track(source)
            .filter(|track| rack::is_mt_track(track) && track.external_drum_pad.is_none())
        else {
            return;
        };
        let plugin = track.plugin.as_ref().unwrap();
        let request = DrumRackRequest {
            project: self.ui.project.id,
            source,
            path: plugin.path.clone(),
            class_id: plugin.class_id.clone(),
            operation,
        };
        self.reset_live_notes();
        if let Some(engine) = &self.engine {
            self.snapshot = Some(SnapshotAction::ExternalDrums(request));
            engine.request_states();
            self.message =
                "Capturing current MT instrument states before the drum-rack transaction".into();
        } else {
            self.apply_drum_rack(request);
        }
    }

    pub(super) fn apply_drum_rack(&mut self, request: DrumRackRequest) {
        let current = self.ui.project.id == request.project
            && self
                .ui
                .project
                .find_track(request.source)
                .is_some_and(|track| {
                    rack::is_mt_track(track)
                        && track.external_drum_pad.is_none()
                        && track.plugin.as_ref().is_some_and(|plugin| {
                            plugin.path == request.path && plugin.class_id == request.class_id
                        })
                });
        if !current || self.drum_rack_busy() {
            self.message =
                "Drum rack request cancelled because its source or recording state changed".into();
            return;
        }
        let mut candidate = self.ui.project.clone();
        let result = match request.operation {
            DrumRackOperation::Create => rack::create(&mut candidate, request.source),
            DrumRackOperation::Add(note) => rack::add_pad(&mut candidate, request.source, note)
                .map(|_| {
                    serde_json::to_vec(&candidate).ok() != serde_json::to_vec(&self.ui.project).ok()
                }),
            DrumRackOperation::Rebuild => rack::rebuild(&mut candidate, request.source),
            DrumRackOperation::Preset(preset) => {
                rack::preset(&mut candidate, request.source, preset)
            }
        };
        match result {
            Ok(false) => self.message = "Drum rack already has these settings".into(),
            Ok(true) => {
                self.ui.checkpoint();
                self.ui.project = candidate;
                self.ui.project_changed();
                self.sync_needed = true;
                self.parameters.clear();
                self.parameter_track = None;
                self.message = match request.operation {
                    DrumRackOperation::Create => "Shared drum kit prepared · one MT instrument · editable MIDI lanes · one Undo".into(),
                    DrumRackOperation::Add(note) => format!("{} MIDI lane added · existing MT kit reused · one Undo",rack::pad_name(note)),
                    DrumRackOperation::Rebuild => "Pad MIDI rebuilt from source · pad mixer/effects preserved · one Undo".into(),
                    DrumRackOperation::Preset(preset) => format!("{} pad tone applied · pad gain/pan/effect racks replaced · source and MT mapping retained · one Undo",preset.label()),
                };
            }
            Err(error) => self.message = error,
        }
    }

    pub(super) fn audition_drum_pad(&mut self, source: Uuid, note: u8, velocity: f32) {
        if !velocity.is_finite() || !(0.0..=1.0).contains(&velocity) || note > 127 {
            return;
        }
        if !self
            .ui
            .project
            .find_track(source)
            .is_some_and(rack::is_mt_track)
        {
            return;
        }
        if self
            .ui
            .project
            .find_track(source)
            .is_some_and(|track| track.render_cache.is_some())
        {
            if self.composition_recording() {
                self.message = "Unfreeze the shared kit before recording".into();
                return;
            }
            self.ui.checkpoint();
            self.ui.project.find_track_mut(source).unwrap().render_cache = None;
            self.ui.project_changed();
            self.sync_needed = true;
        }
        if self.sync_needed {
            self.sync();
        }
        self.note(source, note, velocity, true);
        self.note(source, note, 0.0, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn app(directory: &Path) -> (App, Uuid) {
        let mut app = crate::tests::offline_app(directory);
        app.runtime_root = directory.to_owned();
        let id = app.ui.project.add_track(TrackKind::Midi);
        let track = app.ui.project.find_track_mut(id).unwrap();
        track.plugin = Some(model::PluginRef {
            path: "MT.vst3".into(),
            class_id: rack::MT_CLASS_ID.into(),
            name: "MT-PowerDrumKit".into(),
            state: vec![1, 2, 3],
            parameters: Default::default(),
        });
        track.clips.push(Clip::midi(
            "Original kit",
            2.0,
            4.0,
            vec![
                Note {
                    pitch: 36,
                    start_beat: 0.0,
                    length_beats: 0.25,
                    velocity: 0.8,
                    string_position: None,
                },
                Note {
                    pitch: 38,
                    start_beat: 1.0,
                    length_beats: 0.25,
                    velocity: 0.7,
                    string_position: None,
                },
            ],
        ));
        (app, id)
    }
    #[test]
    fn shared_kit_is_one_undo_and_per_pad_effects_are_deferred() {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, id) = app(directory.path());
        let original = serde_json::to_vec(&app.ui.project).unwrap();
        let source = app.ui.project.find_track(id).unwrap().clone();
        app.perform(UiAction::CreateExternalDrumRack { track: id });
        assert_eq!(app.ui.project.tracks.len(), 18);
        assert_eq!(
            app.ui
                .project
                .tracks
                .iter()
                .filter(|track| track.plugin.is_some())
                .count(),
            1
        );
        assert_eq!(
            serde_json::to_value(&app.ui.project.find_track(id).unwrap().plugin).unwrap(),
            serde_json::to_value(&source.plugin).unwrap()
        );
        assert_eq!(
            serde_json::to_value(&app.ui.project.find_track(id).unwrap().clips).unwrap(),
            serde_json::to_value(&source.clips).unwrap()
        );
        let before = serde_json::to_vec(&app.ui.project).unwrap();
        app.perform(UiAction::ApplyExternalDrumPreset {
            rack: id,
            preset: PadPreset::Metal,
        });
        assert_eq!(serde_json::to_vec(&app.ui.project).unwrap(), before);
        crate::tests::undo_project_for_test(&mut app);
        assert_eq!(serde_json::to_vec(&app.ui.project).unwrap(), original);
    }
    #[test]
    fn stale_request_and_pending_take_cannot_modify_rack() {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, id) = app(directory.path());
        let before = serde_json::to_vec(&app.ui.project).unwrap();
        app.apply_drum_rack(DrumRackRequest {
            project: Uuid::new_v4(),
            source: id,
            path: "MT.vst3".into(),
            class_id: rack::MT_CLASS_ID.into(),
            operation: DrumRackOperation::Create,
        });
        assert_eq!(serde_json::to_vec(&app.ui.project).unwrap(), before);
        app.takes.insert(id, crate::tests::take(id, 0.0));
        app.perform(UiAction::CreateExternalDrumRack { track: id });
        assert_eq!(serde_json::to_vec(&app.ui.project).unwrap(), before);
    }

    #[test]
    fn every_pad_tap_reuses_kit_without_creating_tracks_or_undo_steps() {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, source) = app(directory.path());
        let before_plain = serde_json::to_vec(&app.ui.project).unwrap();
        for (note, _) in rack::MAIN_PADS {
            app.audition_drum_pad(source, note, 0.8);
        }
        assert_eq!(serde_json::to_vec(&app.ui.project).unwrap(), before_plain);
        app.perform(UiAction::CreateExternalDrumRack { track: source });
        let before = serde_json::to_vec(&app.ui.project).unwrap();
        for _ in 0..20 {
            for (note, _) in rack::MAIN_PADS {
                app.audition_drum_pad(source, note, 0.8);
            }
        }
        assert!(app.live_notes.held.is_empty());
        assert_eq!(serde_json::to_vec(&app.ui.project).unwrap(), before);
        crate::tests::undo_project_for_test(&mut app);
        assert_eq!(serde_json::to_vec(&app.ui.project).unwrap(), before_plain);
    }

    #[test]
    fn computer_keys_on_a_lane_all_play_that_one_voice_without_instrument_prompt() {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, source) = app(directory.path());
        app.perform(UiAction::CreateExternalDrumRack { track: source });
        let lane = app
            .ui
            .project
            .find_track(source)
            .unwrap()
            .external_drum_rack
            .as_ref()
            .unwrap()
            .bindings
            .iter()
            .find(|binding| binding.input_note == 38)
            .unwrap()
            .track_id;
        for pitch in [60, 62, 76] {
            app.note_at(lane, pitch, 0.75, true, None, NoteSource::Ui);
            assert!(
                app.live_notes
                    .held
                    .keys()
                    .all(|(id, _, note)| *id == lane && *note == 38)
            );
            app.note_at(lane, pitch, 0.0, false, None, NoteSource::Ui);
            assert!(app.live_notes.held.is_empty());
        }
        assert!(!app.message.contains("Load Noctave"));
        assert_eq!(shared_kit_for_lane(&app.ui.project, lane), Some(source));
    }

    #[test]
    fn empty_shared_kit_has_all_recordable_midi_lanes() {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, source) = app(directory.path());
        app.ui.project.find_track_mut(source).unwrap().clips.clear();
        app.perform(UiAction::CreateExternalDrumRack { track: source });
        app.ui.project.find_track_mut(source).unwrap().armed = true;
        app.ui.project.loop_region = Some([0.0, 4.0]);
        let before = serde_json::to_vec(&app.ui.project).unwrap();
        app.queue_recording(source);
        assert_eq!(app.midi_recording_targets().len(), 17);
        assert!(app.message.contains("audio device"));
        assert!(app.pending_recording.is_none() && app.takes.is_empty());
        assert_eq!(serde_json::to_vec(&app.ui.project).unwrap(), before);
    }
    #[test]
    fn child_midi_filter_routes_each_input_note_once() {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, id) = app(directory.path());
        app.perform(UiAction::CreateExternalDrumRack { track: id });
        let children: Vec<_> = app
            .ui
            .project
            .find_track(id)
            .unwrap()
            .external_drum_rack
            .as_ref()
            .unwrap()
            .bindings
            .iter()
            .map(|b| (b.input_note, b.track_id))
            .collect();
        for (_, child) in &children {
            app.ui.project.find_track_mut(*child).unwrap().armed = true;
        }
        app.route_midi_events(vec![midi_io::MidiEvent {
            message: MidiMessage::NoteOn {
                channel: 0,
                pitch: 36,
                velocity: 0.8,
            },
            received_at: Instant::now(),
            timestamp_micros: 0,
        }]);
        assert!(
            app.live_notes
                .held
                .keys()
                .any(|(track, _, pitch)| *track == children[0].1 && *pitch == 36)
        );
        assert!(
            !app.live_notes
                .held
                .keys()
                .any(|(track, _, _)| *track == children[1].1)
        );
    }

    #[test]
    fn armed_source_takes_precedence_over_its_armed_pads() {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, source) = app(directory.path());
        app.perform(UiAction::CreateExternalDrumRack { track: source });
        for track in &mut app.ui.project.tracks {
            track.armed = true;
        }
        app.route_midi_events(vec![midi_io::MidiEvent {
            message: MidiMessage::NoteOn {
                channel: 0,
                pitch: 36,
                velocity: 0.8,
            },
            received_at: Instant::now(),
            timestamp_micros: 0,
        }]);
        assert_eq!(app.live_notes.held.len(), 1);
        assert!(app.live_notes.held.keys().all(|(id, _, _)| *id == source));
        // Release follows the remembered source even if arming changes.
        app.ui.project.find_track_mut(source).unwrap().armed = false;
        app.route_midi_events(vec![midi_io::MidiEvent {
            message: MidiMessage::NoteOff {
                channel: 0,
                pitch: 36,
            },
            received_at: Instant::now(),
            timestamp_micros: 1,
        }]);
        assert!(app.live_notes.held.is_empty());
        assert!(app.note_routes.is_empty());
    }

    #[test]
    fn source_armed_capture_commits_pad_takes_without_rebuilding_the_archive() {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, source) = app(directory.path());
        app.perform(UiAction::CreateExternalDrumRack { track: source });
        let children: Vec<_> = app
            .ui
            .project
            .find_track(source)
            .unwrap()
            .external_drum_rack
            .as_ref()
            .unwrap()
            .bindings
            .iter()
            .map(|binding| binding.track_id)
            .collect();
        // Arming both the group and a pad still creates one take per pad.
        for track in &mut app.ui.project.tracks {
            track.armed = true;
        }
        assert_eq!(app.midi_recording_targets(), children);
        let before = serde_json::to_vec(&app.ui.project).unwrap();
        let archived =
            serde_json::to_vec(&app.ui.project.find_track(source).unwrap().clips).unwrap();
        for child in &children {
            app.takes.insert(*child, crate::tests::take(*child, 0.0));
        }
        for (pitch, velocity) in [(36, 0.63), (38, 0.91)] {
            app.route_midi_events(vec![
                midi_io::MidiEvent {
                    message: MidiMessage::NoteOn {
                        channel: 0,
                        pitch,
                        velocity,
                    },
                    received_at: Instant::now(),
                    timestamp_micros: 0,
                },
                midi_io::MidiEvent {
                    message: MidiMessage::NoteOff { channel: 0, pitch },
                    received_at: Instant::now(),
                    timestamp_micros: 1,
                },
            ]);
        }
        assert!(app.live_notes.held.is_empty());
        let kick = app
            .ui
            .project
            .find_track(source)
            .unwrap()
            .external_drum_rack
            .as_ref()
            .unwrap()
            .bindings
            .iter()
            .find(|binding| binding.input_note == 36)
            .unwrap()
            .track_id;
        let snare = app
            .ui
            .project
            .find_track(source)
            .unwrap()
            .external_drum_rack
            .as_ref()
            .unwrap()
            .bindings
            .iter()
            .find(|binding| binding.input_note == 38)
            .unwrap()
            .track_id;
        assert_eq!(app.takes[&kick].notes.len(), 1);
        assert_eq!(app.takes[&snare].notes.len(), 1);
        app.stop_recording();
        assert!(app.takes.is_empty());
        assert_eq!(
            serde_json::to_vec(&app.ui.project.find_track(source).unwrap().clips).unwrap(),
            archived
        );
        for (child, pitch, velocity) in [(kick, 36, 0.63), (snare, 38, 0.91)] {
            let recorded = app
                .ui
                .project
                .find_track(child)
                .unwrap()
                .clips
                .iter()
                .find(|clip| clip.start_beat == 0.0)
                .expect("New pad take is immediately audible");
            let notes = recorded.effective_notes();
            assert_eq!(notes.len(), 1);
            assert_eq!(notes[0].pitch, pitch);
            assert_eq!(notes[0].velocity, velocity);
        }
        crate::tests::undo_project_for_test(&mut app);
        assert_eq!(serde_json::to_vec(&app.ui.project).unwrap(), before);
    }

    #[test]
    fn mapped_source_and_direct_pad_capture_release_on_all_notes_off() {
        for source_armed in [true, false] {
            for controller in [120, 123] {
                let directory = tempfile::tempdir().unwrap();
                let (mut app, source) = app(directory.path());
                app.perform(UiAction::CreateExternalDrumRack { track: source });
                let parent = app.ui.project.find_track_mut(source).unwrap();
                parent.armed = source_armed;
                let binding = &mut parent.external_drum_rack.as_mut().unwrap().bindings[0];
                binding.output_note = 40;
                let child = binding.track_id;
                app.ui.project.find_track_mut(child).unwrap().armed = !source_armed;
                for target in app.midi_recording_targets() {
                    app.takes.insert(target, crate::tests::take(target, 0.0));
                }
                app.route_midi_events(vec![midi_io::MidiEvent {
                    message: MidiMessage::NoteOn {
                        channel: 0,
                        pitch: 36,
                        velocity: 0.8,
                    },
                    received_at: Instant::now(),
                    timestamp_micros: 0,
                }]);
                assert!(app.takes[&child].active.contains_key(&40));
                assert!(!app.takes.contains_key(&source));
                app.route_midi_events(vec![midi_io::MidiEvent {
                    message: MidiMessage::ControlChange {
                        channel: 0,
                        controller,
                        value: 0,
                    },
                    received_at: Instant::now(),
                    timestamp_micros: 1,
                }]);
                assert!(app.live_notes.held.is_empty());
                assert!(app.takes[&child].active.is_empty());
                assert_eq!(app.takes[&child].notes.len(), 1);
                assert_eq!(app.takes[&child].notes[0].pitch, 40);
            }
        }
    }

    #[test]
    fn child_all_notes_off_preserves_held_sibling_or_parent_voices_in_the_same_kit() {
        for controller in [120, 123] {
            for held_input in [NoteSource::Ui, NoteSource::Midi(1)] {
                for held_on_parent in [false, true] {
                    let directory = tempfile::tempdir().unwrap();
                    let (mut app, source) = app(directory.path());
                    app.perform(UiAction::CreateExternalDrumRack { track: source });
                    let bindings = &app
                        .ui
                        .project
                        .find_track(source)
                        .unwrap()
                        .external_drum_rack
                        .as_ref()
                        .unwrap()
                        .bindings;
                    let kick = bindings
                        .iter()
                        .find(|binding| binding.input_note == 36)
                        .unwrap()
                        .track_id;
                    let snare = bindings
                        .iter()
                        .find(|binding| binding.input_note == 38)
                        .unwrap()
                        .track_id;
                    app.ui.project.find_track_mut(kick).unwrap().armed = true;
                    app.takes.insert(kick, crate::tests::take(kick, 0.0));
                    let held_track = if held_on_parent { source } else { snare };
                    app.note_at(held_track, 38, 0.7, true, None, held_input);
                    app.route_midi_events(vec![midi_io::MidiEvent {
                        message: MidiMessage::NoteOn {
                            channel: 0,
                            pitch: 36,
                            velocity: 0.8,
                        },
                        received_at: Instant::now(),
                        timestamp_micros: 0,
                    }]);
                    assert!(app.takes[&kick].active.contains_key(&36));
                    app.route_midi_events(vec![midi_io::MidiEvent {
                        message: MidiMessage::ControlChange {
                            channel: 0,
                            controller,
                            value: 0,
                        },
                        received_at: Instant::now(),
                        timestamp_micros: 1,
                    }]);
                    assert!(app.takes[&kick].active.is_empty());
                    assert_eq!(app.takes[&kick].notes.len(), 1);
                    assert_eq!(app.live_notes.held.len(), 1);
                    assert!(
                        app.live_notes
                            .held
                            .contains_key(&(held_track, held_input, 38))
                    );
                    // This is the forwarding decision: a global kit controller
                    // must wait for the sibling/parent voice to be released.
                    assert!(app.has_held_instrument_voice(kick));
                    assert!(app.has_held_instrument_voice(source));
                    app.note_at(held_track, 38, 0.0, false, None, held_input);
                    assert!(!app.has_held_instrument_voice(kick));
                    assert!(app.live_notes.held.is_empty());
                }
            }
        }
    }

    #[test]
    fn unrelated_or_replaced_instruments_do_not_block_shared_kit_all_notes_off() {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, source) = app(directory.path());
        app.perform(UiAction::CreateExternalDrumRack { track: source });
        let kick = app
            .ui
            .project
            .find_track(source)
            .unwrap()
            .external_drum_rack
            .as_ref()
            .unwrap()
            .bindings
            .iter()
            .find(|binding| binding.input_note == 36)
            .unwrap()
            .track_id;
        let other = app.ui.project.add_track(TrackKind::Midi);
        app.ui
            .project
            .find_track_mut(other)
            .unwrap()
            .native_instrument = Some(noctave_lab::synth::NativeInstrument::Synth(
            Default::default(),
        ));
        app.note_at(other, 60, 0.7, true, None, NoteSource::Ui);
        assert!(app.has_held_instrument_voice(other));
        assert!(!app.has_held_instrument_voice(kick));
        assert!(!app.has_held_instrument_voice(source));

        // A deliberately replaced lane no longer belongs to the shared kit.
        app.ui
            .project
            .find_track_mut(kick)
            .unwrap()
            .native_instrument = Some(noctave_lab::synth::NativeInstrument::Synth(
            Default::default(),
        ));
        app.note_at(kick, 36, 0.7, true, None, NoteSource::Ui);
        assert!(app.has_held_instrument_voice(kick));
        assert!(!app.has_held_instrument_voice(source));
    }

    #[test]
    fn replaced_pad_keeps_independent_direct_recording_while_source_route_ignores_it() {
        let directory = tempfile::tempdir().unwrap();
        let (mut app, source) = app(directory.path());
        app.perform(UiAction::CreateExternalDrumRack { track: source });
        let child = app
            .ui
            .project
            .find_track(source)
            .unwrap()
            .external_drum_rack
            .as_ref()
            .unwrap()
            .bindings[0]
            .track_id;
        let pad = app.ui.project.find_track_mut(child).unwrap();
        pad.plugin = None;
        pad.native_instrument = Some(noctave_lab::synth::NativeInstrument::Synth(
            Default::default(),
        ));
        pad.armed = true;
        assert_eq!(app.midi_recording_targets(), vec![child]);
        assert_eq!(capture_route(&app.ui.project, child, 36), Some((child, 36)));
        assert_eq!(capture_route(&app.ui.project, source, 36), None);
        app.takes.insert(child, crate::tests::take(child, 0.0));
        app.route_midi_events(vec![
            midi_io::MidiEvent {
                message: MidiMessage::NoteOn {
                    channel: 0,
                    pitch: 36,
                    velocity: 0.72,
                },
                received_at: Instant::now(),
                timestamp_micros: 0,
            },
            midi_io::MidiEvent {
                message: MidiMessage::NoteOff {
                    channel: 0,
                    pitch: 36,
                },
                received_at: Instant::now(),
                timestamp_micros: 1,
            },
        ]);
        assert_eq!(app.takes[&child].notes.len(), 1);
        assert_eq!(app.takes[&child].notes[0].pitch, 36);
        assert_eq!(app.takes[&child].notes[0].velocity, 0.72);
    }
}
