use super::*;
use crate::external_drum_rack as rack;
use crate::model::{Clip, Note, PluginRef, TrackRenderCache};

fn cached_kit(directory: &Path) -> (Project, Uuid, Vec<Uuid>) {
    let mut project = Project::new();
    project.master_gain = 1.0;
    let source = project.add_track(TrackKind::Midi);
    let track = project.find_track_mut(source).unwrap();
    track.gain = 0.5;
    track.pan = 0.25;
    track.plugin = Some(PluginRef {
        path: "not-loaded-MT.vst3".into(),
        class_id: rack::MT_CLASS_ID.into(),
        name: "MT-PowerDrumKit".into(),
        state: vec![1, 2],
        parameters: Default::default(),
    });
    track.clips.push(Clip::midi(
        "Retained source",
        0.0,
        2.0,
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
                velocity: 0.8,
                string_position: None,
            },
        ],
    ));
    rack::create(&mut project, source).unwrap();
    // Exercise the retained 0.18 playback contract deliberately. New creation
    // now uses one shared source, covered separately below.
    let reference = project.find_track(source).unwrap().plugin.clone();
    let metadata = project
        .find_track_mut(source)
        .unwrap()
        .external_drum_rack
        .as_mut()
        .unwrap();
    metadata.shared_instance = false;
    metadata
        .bindings
        .retain(|binding| matches!(binding.input_note, 36 | 38));
    let ids: Vec<_> = project
        .find_track(source)
        .unwrap()
        .external_drum_rack
        .as_ref()
        .unwrap()
        .bindings
        .iter()
        .map(|binding| binding.track_id)
        .collect();
    project
        .tracks
        .retain(|track| track.id == source || ids.contains(&track.id));
    for (index, id) in ids.iter().enumerate() {
        project.find_track_mut(*id).unwrap().plugin = reference.clone();
        let path = directory.join(format!("pad-{index}.wav"));
        let mut writer = hound::WavWriter::create(
            &path,
            hound::WavSpec {
                channels: 2,
                sample_rate: 48000,
                bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float,
            },
        )
        .unwrap();
        for _ in 0..48000 {
            writer.write_sample(0.125_f32 * (index + 1) as f32).unwrap();
            writer.write_sample(0.125_f32 * (index + 1) as f32).unwrap();
        }
        writer.finalize().unwrap();
        let signature = project.render_signature(project.find_track(*id).unwrap());
        project.find_track_mut(*id).unwrap().render_cache = Some(TrackRenderCache {
            signature,
            path: path.to_string_lossy().into_owned(),
            length_beats: 2.0,
            storage: Default::default(),
        });
    }
    (project, source, ids)
}

fn shared_kit() -> (Project, Uuid, Vec<Uuid>) {
    let mut project = Project::new();
    project.master_gain = 1.0;
    let source = project.add_track(TrackKind::Midi);
    let track = project.find_track_mut(source).unwrap();
    track.gain = 0.5;
    track.pan = 0.25;
    track.plugin = Some(PluginRef {
        path: "not-loaded-MT.vst3".into(),
        class_id: rack::MT_CLASS_ID.into(),
        name: "MT-PowerDrumKit".into(),
        state: vec![1, 2],
        parameters: Default::default(),
    });
    track.clips.push(Clip::midi(
        "Archived original",
        1.0,
        2.0,
        vec![
            Note {
                pitch: 36,
                start_beat: 0.5,
                length_beats: 0.25,
                velocity: 0.35,
                string_position: None,
            },
            Note {
                pitch: 38,
                start_beat: 1.0,
                length_beats: 0.5,
                velocity: 0.9,
                string_position: None,
            },
        ],
    ));
    rack::create(&mut project, source).unwrap();
    let lanes = project
        .find_track(source)
        .unwrap()
        .external_drum_rack
        .as_ref()
        .unwrap()
        .bindings
        .iter()
        .map(|binding| binding.track_id)
        .collect();
    (project, source, lanes)
}

fn shared_lane(project: &Project, source: Uuid, note: u8) -> Uuid {
    project
        .find_track(source)
        .unwrap()
        .external_drum_rack
        .as_ref()
        .unwrap()
        .bindings
        .iter()
        .find(|binding| binding.input_note == note)
        .unwrap()
        .track_id
}

fn attach_shared_cache(project: &mut Project, source: Uuid, directory: &Path) {
    let path = directory.join("shared-drums.wav");
    let mut writer = hound::WavWriter::create(
        &path,
        hound::WavSpec {
            channels: 2,
            sample_rate: 48000,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        },
    )
    .unwrap();
    for _ in 0..72000 {
        writer.write_sample(0.25_f32).unwrap();
        writer.write_sample(0.25_f32).unwrap();
    }
    writer.finalize().unwrap();
    let signature = project.render_signature(project.find_track(source).unwrap());
    project.find_track_mut(source).unwrap().render_cache = Some(TrackRenderCache {
        signature,
        path: path.to_string_lossy().into_owned(),
        length_beats: 3.0,
        storage: Default::default(),
    });
}

#[test]
fn shared_rack_has_one_instrument_and_uses_editable_lanes_only() {
    let (mut project, source, lanes) = shared_kit();
    assert_eq!(lanes.len(), rack::MAIN_PADS.len());
    let root = project.find_track_mut(source).unwrap();
    let ClipContent::Midi { notes } = &mut root.clips[0].content else {
        panic!("MIDI source");
    };
    notes[0].velocity = 0.01;
    let original = serde_json::to_vec(&project).unwrap();
    let runtime = external_drum_runtime_project(&project);
    assert_eq!(
        runtime
            .tracks
            .iter()
            .filter(|track| track.plugin.is_some())
            .count(),
        1
    );
    let root = runtime.find_track(source).unwrap();
    assert!(!root.muted);
    let notes: Vec<_> = root.clips.iter().flat_map(Clip::effective_notes).collect();
    assert_eq!(notes.len(), 2, "Archived source MIDI must not play twice");
    assert!(
        notes
            .iter()
            .any(|note| note.pitch == 36 && note.velocity == 0.35)
    );
    assert!(
        notes
            .iter()
            .any(|note| note.pitch == 38 && note.velocity == 0.9)
    );
    assert!(lanes.iter().all(|id| {
        let lane = runtime.find_track(*id).unwrap();
        lane.plugin.is_none()
            && lane.native_instrument.is_none()
            && lane.render_cache.is_none()
            && lane.effects.is_empty()
            && lane.clips.is_empty()
            && lane.muted
            && !lane.solo
    }));
    assert_eq!(serde_json::to_vec(&project).unwrap(), original);
}

#[test]
fn shared_root_renderer_is_retained_across_lane_edits_and_pad_auditions() {
    let directory = tempfile::tempdir().unwrap();
    let (mut project, source, _) = shared_kit();
    let snare = shared_lane(&project, source, 38);
    attach_shared_cache(&mut project, source, directory.path());
    let mut renderer = Renderer::new(project.clone(), directory.path(), 48000).unwrap();
    let root = renderer
        .tracks
        .iter_mut()
        .find(|track| track.track.id == source)
        .unwrap();
    root.base_state = vec![9, 8, 7];
    renderer.queue_live_note(source, 36, 0.7, true);
    renderer.queue_live_note(snare, 38, 0.4, true);
    renderer.queue_live_note(snare, 38, 0.0, false);
    let root = renderer
        .tracks
        .iter()
        .find(|track| track.track.id == source)
        .unwrap();
    assert_eq!(root.pending.len(), 3);
    assert_eq!(root.pending[1].0.note, 38);
    assert_eq!(root.pending[1].0.velocity, 0.4);
    assert_eq!(renderer.external_drum_control_targets(source), vec![source]);
    assert_eq!(renderer.external_drum_control_targets(snare), vec![source]);
    assert!(
        renderer
            .tracks
            .iter()
            .filter(|track| track.track.id != source)
            .all(|track| {
                track.plugin.is_none() && track.synth.is_none() && track.pending.is_empty()
            })
    );

    // Cache-backed source supplies a deterministic stand-in for the retained
    // renderer. Existing pending voices and source state prove the keep path
    // survives adding/editing child metadata; no native SKIP click is simulated.
    project.find_track_mut(snare).unwrap().name = "Snare lane edited".into();
    renderer.set_project(project, directory.path()).unwrap();
    let root = renderer
        .tracks
        .iter()
        .find(|track| track.track.id == source)
        .unwrap();
    assert_eq!(root.base_state, [9, 8, 7]);
    assert_eq!(root.pending.len(), 3);
    renderer.play();
    let mut frames = [[0.0; 2]; BLOCK];
    renderer.render(&[], &mut frames).unwrap();
    assert_eq!(frames[0], [0.09375, 0.125]);
}

#[test]
fn shared_lanes_merge_timing_mapping_mute_solo_and_capture_once() {
    let directory = tempfile::tempdir().unwrap();
    let (mut project, source, lanes) = shared_kit();
    let kick_lane = shared_lane(&project, source, 36);
    let snare = shared_lane(&project, source, 38);
    project
        .find_track_mut(source)
        .unwrap()
        .external_drum_rack
        .as_mut()
        .unwrap()
        .bindings
        .iter_mut()
        .find(|binding| binding.input_note == 36)
        .unwrap()
        .output_note = 35;
    let ClipContent::Midi { notes } =
        &mut project.find_track_mut(kick_lane).unwrap().clips[0].content
    else {
        panic!("MIDI lane");
    };
    notes[0].pitch = 76;
    let retained = serde_json::to_vec(&project).unwrap();
    let runtime = external_drum_runtime_project(&project);
    let kick = runtime
        .find_track(source)
        .unwrap()
        .clips
        .iter()
        .flat_map(Clip::effective_notes)
        .find(|note| note.pitch == 35)
        .unwrap();
    assert_eq!(kick.start_beat, 0.5);
    assert_eq!(kick.length_beats, 0.25);
    assert_eq!(kick.velocity, 0.35);
    assert_eq!(serde_json::to_vec(&project).unwrap(), retained);
    project.find_track_mut(kick_lane).unwrap().muted = true;
    let runtime = external_drum_runtime_project(&project);
    assert_eq!(runtime.find_track(source).unwrap().clips.len(), 1);
    project.find_track_mut(kick_lane).unwrap().muted = false;
    project.find_track_mut(snare).unwrap().solo = true;
    let runtime = external_drum_runtime_project(&project);
    assert!(runtime.find_track(source).unwrap().solo);
    assert_eq!(runtime.find_track(source).unwrap().clips.len(), 1);
    project.find_track_mut(snare).unwrap().solo = false;

    // Keep the failed plug-in load visible while inspecting scheduling data.
    // The dummy descriptor cannot load any native instrument in this test.
    let mut renderer = Renderer::new(Project::new(), directory.path(), 48000).unwrap();
    let error = renderer
        .set_project(project.clone(), directory.path())
        .unwrap_err();
    assert_eq!(
        error.lines().count(),
        1,
        "Only the parent may attempt an instrument load"
    );
    let root = renderer
        .tracks
        .iter()
        .find(|track| track.track.id == source)
        .unwrap();
    assert_eq!(root.events.iter().filter(|event| event.on).count(), 2);
    assert!(root.events.iter().any(|event| {
        event.on && event.note == 35 && event.beat == 1.5 && event.sequence_track == kick_lane
    }));
    assert!(root.events.iter().any(|event| {
        event.on && event.note == 38 && event.beat == 2.0 && event.sequence_track == snare
    }));
    renderer.set_midi_recording_tracks(HashSet::from([snare]));
    assert!(!renderer.midi_recording_tracks.contains(&source));
    assert!(!renderer.midi_recording_tracks.contains(&kick_lane));
    assert!(renderer.midi_recording_tracks.contains(&snare));
    renderer.set_midi_recording_tracks(HashSet::from([source]));
    assert!(
        lanes
            .iter()
            .all(|id| renderer.midi_recording_tracks.contains(id))
    );
    renderer.queue_live_note(source, 36, 0.75, true);
    renderer.queue_live_note(snare, 36, 0.75, true);
    renderer.queue_live_note(snare, 38, 0.75, true);
    let root = renderer
        .tracks
        .iter()
        .find(|track| track.track.id == source)
        .unwrap();
    assert_eq!(
        root.pending.len(),
        2,
        "Wrong-key input to a lane must be ignored"
    );
    assert_eq!(root.pending[0].0.note, 35);
    assert_eq!(root.pending[1].0.note, 38);

    let mut lane_only = project.clone();
    lane_only.tracks.retain(|track| track.id == kick_lane);
    assert!(
        render_track_cache(
            &lane_only,
            directory.path(),
            &directory.path().join("lane.wav"),
            48000,
        )
        .unwrap_err()
        .contains("shared drum track")
    );

    project.find_track_mut(snare).unwrap().muted = true;
    assert!(renderer.set_project(project, directory.path()).is_err());
    let before = renderer
        .tracks
        .iter()
        .find(|track| track.track.id == source)
        .unwrap()
        .pending
        .len();
    renderer.queue_live_note(source, 38, 0.8, true);
    renderer.queue_live_note(source, 38, 0.0, false);
    let root = renderer
        .tracks
        .iter()
        .find(|track| track.track.id == source)
        .unwrap();
    assert_eq!(
        root.pending.len(),
        before + 1,
        "Muted pad still receives its note-off"
    );
}

#[test]
fn shared_live_keys_keep_separate_voices_when_output_pitches_match() {
    let directory = tempfile::tempdir().unwrap();
    let (mut project, source, _) = shared_kit();
    let snare = shared_lane(&project, source, 38);
    let kick = shared_lane(&project, source, 36);
    project
        .find_track_mut(source)
        .unwrap()
        .external_drum_rack
        .as_mut()
        .unwrap()
        .bindings
        .iter_mut()
        .find(|binding| binding.input_note == 36)
        .unwrap()
        .output_note = 38;
    let mut renderer = Renderer::new(Project::new(), directory.path(), 48000).unwrap();
    assert!(renderer.set_project(project, directory.path()).is_err());
    // A sustaining processor exposes ownership/release collisions that an
    // acoustic one-shot drum could conceal, using the same identified events
    // supplied to the single MT instance.
    let mut settings = crate::synth::SynthSettings::default();
    settings.amp.release_ms = 1.0;
    renderer
        .tracks
        .iter_mut()
        .find(|track| track.track.id == source)
        .unwrap()
        .synth = Some(NativeProcessor::new(
        &NativeInstrument::Synth(settings),
        48000,
    ));
    let voice_count = |renderer: &Renderer| {
        renderer
            .tracks
            .iter()
            .find(|track| track.track.id == source)
            .unwrap()
            .synth
            .as_ref()
            .unwrap()
            .active_voice_count()
    };
    let mut output = [[0.0; 2]; 1024];
    renderer.queue_live_note(source, 38, 0.8, true);
    renderer.queue_live_note(snare, 38, 0.7, true);
    renderer.queue_live_note(kick, 36, 0.6, true);
    let root = renderer
        .tracks
        .iter()
        .find(|track| track.track.id == source)
        .unwrap();
    assert!(root.pending.iter().all(|(event, _)| event.note == 38));
    assert_eq!(
        root.pending
            .iter()
            .map(|(_, id)| id)
            .collect::<HashSet<_>>()
            .len(),
        3
    );
    renderer.render(&[], &mut output).unwrap();
    assert_eq!(voice_count(&renderer), 3);
    renderer.queue_live_note(source, 38, 0.9, true);
    renderer.render(&[], &mut output).unwrap();
    assert_eq!(
        voice_count(&renderer),
        3,
        "The same key still retriggers its own voice"
    );
    for (track, note, remaining) in [(source, 38, 2), (snare, 38, 1), (kick, 36, 0)] {
        renderer.queue_live_note(track, note, 0.0, false);
        renderer.render(&[], &mut output).unwrap();
        assert_eq!(
            voice_count(&renderer),
            remaining,
            "Only the released key may stop"
        );
    }
}

#[test]
fn recording_one_shared_lane_preserves_sibling_sequence_and_live_voices() {
    let directory = tempfile::tempdir().unwrap();
    let (mut project, source, _) = shared_kit();
    let kick = shared_lane(&project, source, 36);
    let snare = shared_lane(&project, source, 38);
    for id in [&kick, &snare] {
        let clip = &mut project.find_track_mut(*id).unwrap().clips[0];
        clip.start_beat = 0.0;
        clip.length_beats = 2.0;
        let ClipContent::Midi { notes } = &mut clip.content else {
            panic!("MIDI lane");
        };
        notes[0].start_beat = 0.0;
        notes[0].length_beats = 2.0;
    }
    let mut renderer = Renderer::new(Project::new(), directory.path(), 48000).unwrap();
    assert!(renderer.set_project(project, directory.path()).is_err());
    // A deterministic native drum processor stands in for the single MT
    // source, exercising the same timeline/live scheduling and release IDs.
    let root = renderer
        .tracks
        .iter_mut()
        .find(|track| track.track.id == source)
        .unwrap();
    root.synth = Some(NativeProcessor::new(
        &NativeInstrument::Drums(Default::default()),
        48000,
    ));
    let voice_count = |renderer: &Renderer| {
        renderer
            .tracks
            .iter()
            .find(|track| track.track.id == source)
            .unwrap()
            .synth
            .as_ref()
            .unwrap()
            .active_voice_count()
    };
    renderer.play();
    renderer.queue_live_note(source, 49, 0.8, true);
    let mut output = [[0.0; 2]; 1024];
    renderer.render(&[], &mut output).unwrap();
    assert_eq!(voice_count(&renderer), 3);
    renderer.set_midi_recording_tracks(HashSet::from([snare]));
    renderer.render(&[], &mut output).unwrap();
    assert_eq!(
        voice_count(&renderer),
        2,
        "Only the captured snare lane is released"
    );
    renderer.set_midi_recording_tracks(HashSet::new());
    renderer.render(&[], &mut output).unwrap();
    assert_eq!(
        voice_count(&renderer),
        3,
        "Only the snare lane is chased on capture exit"
    );
    renderer.set_midi_recording_tracks(HashSet::from([source]));
    renderer.render(&[], &mut output).unwrap();
    assert_eq!(
        voice_count(&renderer),
        1,
        "Group capture releases sequence lanes and keeps live crash"
    );
}

#[test]
fn shared_freeze_requires_owned_lanes_and_rejects_unrelated_audio_graphs() {
    let directory = tempfile::tempdir().unwrap();
    let (project, source, _) = shared_kit();
    let destination = directory.path().join("existing.wav");
    std::fs::write(&destination, b"previous output").unwrap();
    let mut truncated = project.clone();
    truncated.tracks.retain(|track| track.id == source);
    let error = render_track_cache(&truncated, directory.path(), &destination, 48000).unwrap_err();
    assert!(error.contains("include owned MIDI lanes"), "{error}");
    let mut unrelated = project;
    unrelated.add_track(TrackKind::Audio);
    let error = render_track_cache(&unrelated, directory.path(), &destination, 48000).unwrap_err();
    assert!(error.contains("owned MIDI lanes only"), "{error}");
    assert_eq!(std::fs::read(&destination).unwrap(), b"previous output");
    assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 1);
}

#[test]
fn high_quality_exempts_suppressed_shared_lanes_but_not_independent_cached_midi() {
    let directory = tempfile::tempdir().unwrap();
    let (mut project, source, _) = shared_kit();
    let snare = shared_lane(&project, source, 38);
    project.find_track_mut(source).unwrap().name = "Inactive shared parent".into();
    project.find_track_mut(snare).unwrap().name = "Archived snare lane".into();
    project.find_track_mut(snare).unwrap().render_cache = Some(TrackRenderCache {
        signature: "old-independent-pad-cache".into(),
        path: "unused-old-pad.wav".into(),
        length_beats: 128.0,
        storage: Default::default(),
    });
    let destination = directory.path().join("existing.wav");
    std::fs::write(&destination, b"previous output").unwrap();
    let export_error = |candidate: &Project| {
        let error = render_export_wav_with_cancel(
            candidate,
            directory.path(),
            &destination,
            48000,
            true,
            false,
            &AtomicBool::new(false),
        )
        .unwrap_err();
        assert_eq!(std::fs::read(&destination).unwrap(), b"previous output");
        error
    };
    for replaced in [false, true] {
        let mut inactive = project.clone();
        let parent = inactive.find_track_mut(source).unwrap();
        if replaced {
            parent.plugin.as_mut().unwrap().class_id = "00000000000000000000000000000000".into();
        } else {
            parent.external_drum_rack.as_mut().unwrap().enabled = false;
        }
        let runtime = external_drum_runtime_project(&inactive);
        assert!(runtime.find_track(snare).unwrap().muted);
        let error = export_error(&inactive);
        assert!(error.contains("Inactive shared parent"), "{error}");
        assert!(!error.contains("High Quality needs"), "{error}");
    }

    let mut orphan = project.clone();
    orphan.tracks.retain(|track| track.id != source);
    let error = export_error(&orphan);
    assert!(error.contains("High Quality needs"), "{error}");
    assert!(error.contains("Archived snare lane"), "{error}");

    let mut unowned = project.clone();
    unowned.find_track_mut(snare).unwrap().midi_input_note = Some(39);
    let error = export_error(&unowned);
    assert!(error.contains("High Quality needs"), "{error}");
    assert!(error.contains("Archived snare lane"), "{error}");

    let mut independent = project.clone();
    let id = independent.add_track(TrackKind::Midi);
    let archived = independent.find_track(snare).unwrap().clone();
    let track = independent.find_track_mut(id).unwrap();
    track.name = "Independent cached MIDI".into();
    track.render_cache = archived.render_cache;
    track.clips = archived.clips;
    for clip in &mut track.clips {
        clip.id = Uuid::new_v4();
    }
    let error = export_error(&independent);
    assert!(error.contains("High Quality needs"), "{error}");
    assert!(error.contains("Independent cached MIDI"), "{error}");
    assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 1);
}

#[test]
fn shared_export_ignores_lane_archival_caches_fx_and_source_duration() {
    let directory = tempfile::tempdir().unwrap();
    let (mut project, source, _) = shared_kit();
    let snare = shared_lane(&project, source, 38);
    project.find_track_mut(source).unwrap().name = "Shared MT parent".into();
    project.find_track_mut(snare).unwrap().render_cache = Some(TrackRenderCache {
        signature: "old-independent-pad-cache".into(),
        path: "unused-old-pad.wav".into(),
        length_beats: 128.0,
        storage: Default::default(),
    });
    let mut delay = crate::effects::AudioEffect::new(crate::effects::EffectKind::Delay);
    delay.settings = crate::effects::EffectSettings::Delay {
        time_ms: 2000.0,
        feedback: 0.95,
        mix: 1.0,
        repeats_low_pass_hz: None,
    };
    project.find_track_mut(snare).unwrap().effects.push(delay);
    let destination = directory.path().join("existing.wav");
    std::fs::write(&destination, b"previous output").unwrap();
    // HQ must attempt the parent's instrument, never demand one on a metadata
    // lane merely because a retained 0.18 cache is present there.
    let error = render_export_wav_with_cancel(
        &project,
        directory.path(),
        &destination,
        48000,
        true,
        false,
        &AtomicBool::new(false),
    )
    .unwrap_err();
    assert!(error.contains("Shared MT parent"), "{error}");
    assert!(!error.contains("High Quality needs"), "{error}");
    assert_eq!(std::fs::read(&destination).unwrap(), b"previous output");

    // The parent arrangement is an archive. Its longer extent and the lane's
    // old cache/FX must neither play again nor extend the current export tail.
    project.find_track_mut(source).unwrap().clips[0].length_beats = 64.0;
    attach_shared_cache(&mut project, source, directory.path());
    let retained = serde_json::to_vec(&project).unwrap();
    let mut renderer = Renderer::new(project.clone(), directory.path(), 48000).unwrap();
    assert_eq!(effect_render_tail_frames(&renderer), 2 * 48000);
    renderer.play();
    let mut frames = [[0.0; 2]; BLOCK];
    renderer.render(&[], &mut frames).unwrap();
    assert_eq!(frames[0], [0.09375, 0.125]);
    export_wav(&project, directory.path(), &destination, 48000).unwrap();
    let wave = load_wave(&destination).unwrap();
    assert_eq!(
        wave.samples.len(),
        168000,
        "Three beats of MIDI at 120 BPM plus a two-second tail"
    );
    assert_eq!(serde_json::to_vec(&project).unwrap(), retained);
}

#[test]
fn source_is_silent_and_group_gain_pan_apply_once_to_cached_pad_playback() {
    let directory = tempfile::tempdir().unwrap();
    let (project, source, ids) = cached_kit(directory.path());
    let original = serde_json::to_vec(&project).unwrap();
    let mut renderer = Renderer::new(project.clone(), directory.path(), 48000).unwrap();
    assert!(
        renderer
            .tracks
            .iter()
            .find(|track| track.track.id == source)
            .unwrap()
            .plugin
            .is_none()
    );
    assert!(ids.iter().all(|id| {
        renderer
            .tracks
            .iter()
            .find(|track| track.track.id == *id)
            .unwrap()
            .frozen
    }));
    renderer.play();
    let mut frames = [[0.0; 2]; BLOCK];
    renderer.render(&[], &mut frames).unwrap();
    assert_eq!(frames[0], [0.140625, 0.1875]);
    assert_eq!(serde_json::to_vec(&renderer.project).unwrap(), original);
    assert_eq!(serde_json::to_vec(&project).unwrap(), original);
}

#[test]
fn group_mute_solo_and_capture_apply_only_to_owned_children() {
    let directory = tempfile::tempdir().unwrap();
    let (mut project, source, ids) = cached_kit(directory.path());
    project.find_track_mut(source).unwrap().muted = true;
    let runtime = external_drum_runtime_project(&project);
    assert!(ids.iter().all(|id| runtime.find_track(*id).unwrap().muted));
    project.find_track_mut(source).unwrap().muted = false;
    project.find_track_mut(source).unwrap().solo = true;
    let mut renderer = Renderer::new(project, directory.path(), 48000).unwrap();
    assert!(!renderer.effective_project.find_track(source).unwrap().solo);
    assert!(
        ids.iter()
            .all(|id| renderer.effective_project.find_track(*id).unwrap().solo)
    );
    renderer.set_midi_recording_tracks(HashSet::from([source]));
    assert!(
        ids.iter()
            .all(|id| renderer.midi_recording_tracks.contains(id))
    );
    renderer.queue_live_note(source, 36, 0.8, true);
    assert_eq!(
        renderer
            .tracks
            .iter()
            .find(|track| track.track.id == ids[0])
            .unwrap()
            .pending
            .len(),
        1
    );
    assert!(
        renderer
            .tracks
            .iter()
            .find(|track| track.track.id == ids[1])
            .unwrap()
            .pending
            .is_empty()
    );
}

#[test]
fn drum_pad_stems_reconstruct_group_mix_and_source_cannot_be_frozen() {
    let directory = tempfile::tempdir().unwrap();
    let (project, source, pads) = cached_kit(directory.path());
    let mix = directory.path().join("mix.wav");
    let options = crate::export::ExportOptions {
        quality: crate::export::RenderQuality::Draft,
        sample_rate: 48000,
        ..Default::default()
    };
    crate::export::export_audio(
        &project,
        directory.path(),
        &mix,
        crate::export::ExportKind::Mix,
        options,
        &AtomicBool::new(false),
    )
    .unwrap();
    let output = directory.path().join("stems");
    let report = crate::export::export_audio(
        &project,
        directory.path(),
        &output,
        crate::export::ExportKind::Stems,
        options,
        &AtomicBool::new(false),
    )
    .unwrap();
    let waves: Vec<_> = report
        .files
        .iter()
        .filter(|file| file.path.extension().is_some_and(|ext| ext == "wav"))
        .map(|file| load_wave(&file.path).unwrap())
        .collect();
    assert_eq!(
        waves.len(),
        2,
        "The retained source is not an audible extra stem"
    );
    let mixed = load_wave(mix).unwrap();
    for index in 0..48000 {
        for channel in 0..2 {
            let sum: f32 = waves.iter().map(|wave| wave.samples[index][channel]).sum();
            assert!((sum - mixed.samples[index][channel]).abs() < 2e-6);
        }
    }
    let mut source_only = project.clone();
    source_only.tracks.retain(|track| track.id == source);
    let result = render_track_cache(
        &source_only,
        directory.path(),
        &directory.path().join("source.wav"),
        48000,
    );
    assert!(result.unwrap_err().contains("individual drum pads"));

    // Both document faders may legally reach 16. Their combined output must
    // stay unclipped in float stems even though 256 is not a valid stored fader.
    let mut hot = project.clone();
    hot.find_track_mut(source).unwrap().gain = 16.0;
    hot.find_track_mut(source).unwrap().pan = 0.0;
    for id in &pads {
        hot.find_track_mut(*id).unwrap().gain = 16.0;
    }
    let report = crate::export::export_audio(
        &hot,
        directory.path(),
        &directory.path().join("hot-stems"),
        crate::export::ExportKind::Stems,
        options,
        &AtomicBool::new(false),
    )
    .unwrap();
    for (index, file) in report.files.iter().enumerate() {
        let wave = load_wave(&file.path).unwrap();
        assert_eq!(wave.samples[0], [32.0 * (index + 1) as f32; 2]);
    }
}

#[test]
fn silent_mt_guard_checks_triggered_audible_sources_before_faders() {
    let directory = tempfile::tempdir().unwrap();
    let (project, _, ids) = cached_kit(directory.path());
    let mut renderer = Renderer::new(project, directory.path(), 48000).unwrap();
    let index = renderer
        .tracks
        .iter()
        .position(|rt| rt.track.id == ids[0])
        .unwrap();
    // Simulate the zero-output response of a gated fresh native instance.
    renderer.tracks[index].frozen = false;
    assert!(
        renderer.validate_mt_output().is_ok(),
        "Unused pads may stay silent"
    );
    renderer.tracks[index].source_note_seen = true;
    assert!(renderer.validate_mt_output().unwrap_err().contains("SKIP"));
    renderer.tracks[index].source_peak = 0.125;
    renderer.tracks[index].track.gain = 0.0;
    assert!(
        renderer.validate_mt_output().is_ok(),
        "Track gain is intentional"
    );
    renderer.tracks[index].source_peak = 0.0;
    renderer.tracks[index].track.muted = true;
    assert!(renderer.validate_mt_output().is_ok());
    renderer.tracks[index].track.muted = false;
    renderer
        .tracks
        .iter_mut()
        .find(|rt| rt.track.id == ids[1])
        .unwrap()
        .track
        .solo = true;
    assert!(renderer.validate_mt_output().is_ok());
}

#[test]
#[ignore = "Requires installed free MT-PowerDrumKit in its fresh SKIP-gated state"]
fn native_skip_gated_mt_render_preserves_existing_destination() {
    let path = std::env::var("MT_TEST_PLUGIN").expect("Set MT_TEST_PLUGIN to the installed VST3");
    let directory = tempfile::tempdir().unwrap();
    let mut project = Project::new();
    let id = project.add_track(TrackKind::Midi);
    let track = project.find_track_mut(id).unwrap();
    track.name = "Native MT gate check".into();
    track.plugin = Some(PluginRef {
        path,
        class_id: rack::MT_CLASS_ID.into(),
        name: "MT-PowerDrumKit".into(),
        state: Vec::new(),
        parameters: Default::default(),
    });
    track.clips.push(Clip::midi(
        "Kick",
        0.0,
        2.0,
        vec![Note {
            pitch: 36,
            start_beat: 0.0,
            length_beats: 0.25,
            velocity: 0.8,
            string_position: None,
        }],
    ));
    let original = serde_json::to_vec(&project).unwrap();
    let destination = directory.path().join("existing.wav");
    std::fs::write(&destination, b"previous output").unwrap();
    let error = export_wav(&project, directory.path(), &destination, 48000).unwrap_err();
    assert!(error.contains("SKIP"), "{error}");
    assert_eq!(std::fs::read(&destination).unwrap(), b"previous output");
    assert_eq!(serde_json::to_vec(&project).unwrap(), original);
    assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 1);
}

fn routed_mixer(
    effect: crate::effects::AudioEffect,
    rate: u32,
) -> (Project, Uuid, Uuid, DrumAudioMixer) {
    let (mut project, source, _) = shared_kit();
    let snare = shared_lane(&project, source, 38);
    rack::ensure_audio_route(&mut project, snare).unwrap();
    let lane = project.find_track_mut(snare).unwrap();
    lane.gain = 1.0;
    lane.pan = 0.0;
    lane.effects = vec![effect];
    let runtime = external_drum_runtime_project(&project);
    let mut mixer = DrumAudioMixer::new();
    mixer
        .update(&project, &runtime, source, rate, Path::new("."), false)
        .unwrap();
    (project, source, snare, mixer)
}

fn full_wet_delay(time_ms: f32, feedback: f32) -> crate::effects::AudioEffect {
    let mut effect = crate::effects::AudioEffect::new(crate::effects::EffectKind::Delay);
    effect.settings = crate::effects::EffectSettings::Delay {
        time_ms,
        feedback,
        mix: 1.0,
        repeats_low_pass_hz: None,
    };
    effect
}

#[test]
fn configured_audio_outputs_clear_custom_collisions_and_reassigned_old_strips() {
    let (mut project, source, snare, _) = routed_mixer(full_wet_delay(5.0, 0.0), 48_000);
    let plugin = project
        .find_track_mut(source)
        .unwrap()
        .plugin
        .as_mut()
        .unwrap();
    plugin.parameters.insert(52, rack::mt_output_normalized(1)); // Preset China already uses Out 2.
    plugin.parameters.insert(9, 0.67); // Unrelated tone/mixer state remains untouched.
    let saved = serde_json::to_vec(&project).unwrap();
    let runtime = external_drum_runtime_project(&project);
    let reference = runtime.find_track(source).unwrap().plugin.as_ref().unwrap();
    assert_eq!(reference.parameters[&41], rack::mt_output_normalized(1));
    assert_eq!(reference.parameters[&52], rack::mt_output_normalized(0));
    assert_eq!(reference.parameters[&9], 0.67);
    assert_eq!(serde_json::to_vec(&project).unwrap(), saved);

    project
        .find_track_mut(source)
        .unwrap()
        .external_drum_rack
        .as_mut()
        .unwrap()
        .bindings
        .iter_mut()
        .find(|binding| binding.track_id == snare)
        .unwrap()
        .mixer_channel = Some(12);
    let runtime = external_drum_runtime_project(&project);
    let reference = runtime.find_track(source).unwrap().plugin.as_ref().unwrap();
    assert_eq!(
        reference.parameters[&41],
        rack::mt_output_normalized(0),
        "Reassigned old strip returns to main"
    );
    assert_eq!(reference.parameters[&52], rack::mt_output_normalized(1));
    assert_eq!(reference.parameters[&9], 0.67);

    project
        .find_track_mut(source)
        .unwrap()
        .external_drum_rack
        .as_mut()
        .unwrap()
        .bindings
        .iter_mut()
        .find(|binding| binding.track_id == snare)
        .unwrap()
        .audio_output = None;
    let runtime = external_drum_runtime_project(&project);
    assert_eq!(
        runtime
            .find_track(source)
            .unwrap()
            .plugin
            .as_ref()
            .unwrap()
            .parameters[&52],
        rack::mt_output_normalized(1),
        "No route leaves custom outputs available to the raw all-bus downmix"
    );
}

#[test]
fn routed_snare_delay_leaves_kick_dry_and_sums_every_native_bus_once() {
    let (_, _, _, mut mixer) = routed_mixer(full_wet_delay(5.0, 0.0), 1_000);
    let mut left = [99.0; 16];
    let mut right = [99.0; 16];
    let mut calls = [0; 8];
    let peak = mixer
        .mix_outputs(&mut left, &mut right, 8, |bus, l, r| {
            calls[bus] += 1;
            l.fill(0.0);
            r.fill(0.0);
            if bus == 0 {
                l[0] = 0.125;
                r[0] = 0.25;
            } else if bus == 1 {
                l[0] = 0.5;
                r[0] = 0.75;
            } else if bus == 7 {
                l[2] = 0.0625;
                r[2] = 0.03125;
            }
            Ok(())
        })
        .unwrap();
    assert_eq!(calls, [1; 8]);
    assert_eq!(
        peak, 0.75,
        "The source peak includes auxiliary outputs before effects"
    );
    for i in 0..16 {
        let expected = match i {
            0 => [0.125, 0.25],
            2 => [0.0625, 0.03125],
            5 => [0.5, 0.75],
            _ => [0.0; 2],
        };
        assert!(
            (left[i] - expected[0]).abs() < 1e-6 && (right[i] - expected[1]).abs() < 1e-6,
            "frame {i}: {:?} != {expected:?}",
            [left[i], right[i]]
        );
    }
}

#[test]
fn routed_child_fader_and_pan_follow_its_effects_before_parent_rack() {
    let (mut project, source, snare, mut mixer) = routed_mixer(full_wet_delay(3.0, 0.0), 1_000);
    let lane = project.find_track_mut(snare).unwrap();
    lane.gain = 0.5;
    lane.pan = -0.5;
    let runtime = external_drum_runtime_project(&project);
    mixer
        .update(&project, &runtime, source, 1_000, Path::new("."), false)
        .unwrap();
    let mut left = [0.0; 16];
    let mut right = [0.0; 16];
    mixer
        .mix_outputs(&mut left, &mut right, 2, |bus, l, r| {
            l.fill(0.0);
            r.fill(0.0);
            if bus == 1 {
                l[0] = 0.8;
                r[0] = 0.8;
            }
            Ok(())
        })
        .unwrap();
    let mut parent = EffectChain::new(1_000);
    parent.update(&[full_wet_delay(4.0, 0.0)]);
    let mut frames = [[0.0; 2]; 16];
    for i in 0..16 {
        frames[i] = [left[i], right[i]];
    }
    parent.process(&mut frames);
    // Parent gain .5 and pan +.25, after both time effects.
    assert!((frames[7][0] - 0.4).abs() < 1e-6 && (frames[7][1] - 0.2).abs() < 1e-6);
    for (i, frame) in frames.iter().enumerate() {
        if i != 7 {
            assert!(frame.iter().all(|sample| sample.abs() < 1e-6));
        }
    }
    assert!((frames[7][0] * 0.5 * 0.75 - 0.15).abs() < 1e-6);
    assert!((frames[7][1] * 0.5 - 0.1).abs() < 1e-6);
}

#[test]
fn shared_output_scratch_is_reused_and_bypass_preserves_native_samples() {
    let mut effect = full_wet_delay(5.0, 0.8);
    effect.enabled = false;
    let (project, source, _, mut mixer) = routed_mixer(effect, 48_000);
    assert!(!mixer.routes[0].process_effects);
    let pointers = (
        mixer.left.as_ptr(),
        mixer.right.as_ptr(),
        mixer.frames.as_ptr(),
        mixer.dry.as_ptr(),
    );
    let route_delay_capacity = mixer.routes[0].delay.capacity();
    for count in [BLOCK, 1, 37, BLOCK, 3, BLOCK] {
        let mut left = [0.0; BLOCK];
        let mut right = [0.0; BLOCK];
        mixer
            .mix_outputs(&mut left[..count], &mut right[..count], 8, |bus, l, r| {
                l.fill(if bus == 1 { 0.125 } else { 0.0 });
                r.fill(if bus == 1 { -0.0625 } else { 0.0 });
                Ok(())
            })
            .unwrap();
        assert!(left[..count].iter().all(|sample| *sample == 0.125));
        assert!(right[..count].iter().all(|sample| *sample == -0.0625));
        assert_eq!(
            pointers,
            (
                mixer.left.as_ptr(),
                mixer.right.as_ptr(),
                mixer.frames.as_ptr(),
                mixer.dry.as_ptr()
            )
        );
        assert_eq!(mixer.routes[0].delay.capacity(), route_delay_capacity);
    }
    let runtime = external_drum_runtime_project(&project);
    mixer
        .update(&project, &runtime, source, 48_000, Path::new("."), false)
        .unwrap();
    assert_eq!(
        pointers,
        (
            mixer.left.as_ptr(),
            mixer.right.as_ptr(),
            mixer.frames.as_ptr(),
            mixer.dry.as_ptr()
        )
    );
}

#[test]
fn shared_output_edit_retains_snare_delay_history_and_parent_only_fx_storage() {
    let (mut project, source, snare, mut mixer) = routed_mixer(full_wet_delay(5.0, 0.0), 1_000);
    let mut left = [0.0; 3];
    let mut right = [0.0; 3];
    mixer
        .mix_outputs(&mut left, &mut right, 2, |bus, l, r| {
            l.fill(0.0);
            r.fill(0.0);
            if bus == 1 {
                l[0] = 0.5;
                r[0] = 0.25;
            }
            Ok(())
        })
        .unwrap();
    project.find_track_mut(snare).unwrap().pan = 0.5;
    let runtime = external_drum_runtime_project(&project);
    mixer
        .update(&project, &runtime, source, 1_000, Path::new("."), false)
        .unwrap();
    mixer
        .mix_outputs(&mut left, &mut right, 2, |_, l, r| {
            l.fill(0.0);
            r.fill(0.0);
            Ok(())
        })
        .unwrap();
    assert!(
        (left[2] - 0.25).abs() < 1e-6 && (right[2] - 0.25).abs() < 1e-6,
        "Fader edits retain the existing delay tail"
    );

    let mut renderer = Renderer::new(Project::new(), Path::new("."), 48_000).unwrap();
    let error = renderer.set_project(project, Path::new(".")).unwrap_err();
    assert_eq!(
        error.lines().count(),
        1,
        "Only one source load is attempted"
    );
    let root = renderer
        .tracks
        .iter()
        .find(|track| track.track.id == source)
        .unwrap();
    assert_eq!(root.drum_audio.as_ref().unwrap().routes.len(), 1);
    let child = renderer
        .tracks
        .iter()
        .find(|track| track.track.id == snare)
        .unwrap();
    assert!(child.suppressed_drum_lane);
    assert_eq!(
        child.effects.tail_seconds(),
        0.0,
        "Child owns no duplicate DSP chain"
    );
    assert!(
        !renderer
            .effective_project
            .find_track(snare)
            .unwrap()
            .effects
            .is_empty()
    );
}

#[test]
fn child_fft_latency_aligns_unmapped_outputs_and_recording_mode_bypasses_it() {
    let effect = crate::effects::AudioEffect::new(crate::effects::EffectKind::GuitarDenoise);
    let (mut project, source, snare, mut mixer) = routed_mixer(effect, 48_000);
    assert_eq!(mixer.latency, 512);
    assert_eq!(mixer.dry_delay.len(), 512);
    assert_eq!(mixer.routes[0].delay.len(), 0);
    let mut left = [0.0; BLOCK];
    let mut right = [0.0; BLOCK];
    let dry_capacity = mixer.dry_delay.capacity();
    for block in 0..5 {
        mixer
            .mix_outputs(&mut left, &mut right, 2, |bus, l, r| {
                l.fill(if bus == 0 { 0.25 } else { 0.0 });
                r.fill(if bus == 0 { 0.125 } else { 0.0 });
                Ok(())
            })
            .unwrap();
        assert!(
            left.iter()
                .all(|sample| *sample == if block < 4 { 0.0 } else { 0.25 })
        );
        assert!(
            right
                .iter()
                .all(|sample| *sample == if block < 4 { 0.0 } else { 0.125 })
        );
        assert_eq!(
            mixer.dry_delay.capacity(),
            dry_capacity,
            "Compensation cannot allocate during rendering"
        );
    }
    let backing = project.add_track(TrackKind::Audio);
    let mut renderer = Renderer::new(Project::new(), Path::new("."), 48_000).unwrap();
    renderer
        .set_project(project.clone(), Path::new("."))
        .unwrap_err();
    assert_eq!(renderer.max_latency, 512);
    assert_eq!(
        renderer
            .tracks
            .iter()
            .find(|track| track.track.id == backing)
            .unwrap()
            .delay
            .len(),
        512
    );
    project.find_track_mut(snare).unwrap().armed = true;
    let runtime = external_drum_runtime_project(&project);
    let (effective, plan) = crate::recording_mode::effective_project(&runtime, true);
    assert!(plan.active);
    assert!(
        plan.bypassed_effects
            .iter()
            .any(|target| target.track_id == Some(snare))
    );
    mixer
        .update(&project, &effective, source, 48_000, Path::new("."), false)
        .unwrap();
    assert_eq!(mixer.latency, 0);
    assert!(!mixer.routes[0].process_effects);
    let (offline, _) = crate::recording_mode::effective_project(&runtime, false);
    mixer
        .update(&project, &offline, source, 48_000, Path::new("."), false)
        .unwrap();
    assert_eq!(mixer.latency, 512);
}

#[test]
fn configured_child_tails_precede_parent_tails_and_frozen_mix_skips_them() {
    let directory = tempfile::tempdir().unwrap();
    let (mut project, source, snare, _) = routed_mixer(full_wet_delay(2_000.0, 0.5), 48_000);
    project.find_track_mut(source).unwrap().effects = vec![full_wet_delay(1_000.0, 0.5)];
    let mut renderer = Renderer::new(Project::new(), directory.path(), 48_000).unwrap();
    renderer
        .set_project(project.clone(), directory.path())
        .unwrap_err();
    let root = renderer
        .tracks
        .iter()
        .find(|track| track.track.id == source)
        .unwrap();
    let serial_tail =
        root.drum_audio.as_ref().unwrap().tail_seconds() + root.effects.tail_seconds();
    assert!(serial_tail > root.effects.tail_seconds());
    assert_eq!(
        effect_render_tail_frames(&renderer),
        (serial_tail.clamp(2.0, 30.0) * 48_000.0).ceil() as usize
    );
    attach_shared_cache(&mut project, source, directory.path());
    let frozen = Renderer::new(project.clone(), directory.path(), 48_000).unwrap();
    let root = frozen
        .tracks
        .iter()
        .find(|track| track.track.id == source)
        .unwrap();
    assert!(root.frozen);
    assert!(
        root.drum_audio.is_none(),
        "Child FX are already baked in the shared cache"
    );
    assert!(
        frozen
            .tracks
            .iter()
            .filter(|track| track.track.id != source)
            .all(|track| track.effects.tail_seconds() == 0.0)
    );
    project.find_track_mut(snare).unwrap().gain = 0.5;
    assert!(
        Renderer::new(project, directory.path(), 48_000).is_err(),
        "Editing a baked child mix must invalidate its summed cache"
    );
}

#[test]
fn missing_live_shared_instrument_cache_fallback_has_no_duplicate_lane_latency() {
    let directory = tempfile::tempdir().unwrap();
    let effect = crate::effects::AudioEffect::new(crate::effects::EffectKind::GuitarDenoise);
    let (mut project, source, snare, _) = routed_mixer(effect, 48_000);
    project.find_track_mut(snare).unwrap().armed = true;
    attach_shared_cache(&mut project, source, directory.path());
    let mut renderer = Renderer::new(Project::new(), directory.path(), 48_000).unwrap();
    renderer.live_inputs_active = true;
    renderer.set_project(project, directory.path()).unwrap();
    // Live construction reports failure asynchronously while the summed cache
    // remains available with its existing latency and child-mix accounting.
    let started = std::time::Instant::now();
    loop {
        renderer.poll_instrument_startups();
        if renderer
            .tracks
            .iter()
            .find(|track| track.track.id == source)
            .unwrap()
            .instrument_failure
            .is_some()
        {
            break;
        }
        assert!(started.elapsed() < Duration::from_secs(2));
        thread::sleep(Duration::from_millis(1));
    }
    let failures: Vec<_> = renderer
        .instrument_events
        .iter()
        .filter_map(|event| match event {
            EngineEvent::InstrumentFailed {
                track_id, error, ..
            } if *track_id == source => Some(error),
            _ => None,
        })
        .collect();
    assert_eq!(
        failures.len(),
        1,
        "Missing native source stays visible despite usable backing cache"
    );
    let root = renderer
        .tracks
        .iter()
        .find(|track| track.track.id == source)
        .unwrap();
    assert!(root.frozen);
    assert!(root.plugin.is_none());
    assert!(
        root.drum_audio.is_none(),
        "Fallback cache already contains the child mix"
    );
    assert_eq!(renderer.max_latency, 0);
    assert_eq!(effect_render_tail_frames(&renderer), 2 * 48_000);
    renderer.play();
    let mut frames = [[0.0; 2]; BLOCK];
    renderer.render(&[], &mut frames).unwrap();
    assert_eq!(
        frames[0],
        [0.09375, 0.125],
        "Summed cache keeps its original timing and one parent fader"
    );
}

#[test]
#[ignore = "Optimized seven-output FX resource probe; run with --release and --nocapture"]
fn shared_seven_output_fx_load_reuses_buffers_and_reports_cost() {
    let (mut project, source, _) = shared_kit();
    for note in [36, 38, 37, 42, 46, 48, 45] {
        let lane = shared_lane(&project, source, note);
        rack::ensure_audio_route(&mut project, lane).unwrap();
        project.find_track_mut(lane).unwrap().effects = vec![
            crate::effects::AudioEffect::new(crate::effects::EffectKind::Reverb),
            crate::effects::AudioEffect::new(crate::effects::EffectKind::Delay),
        ];
    }
    let runtime = external_drum_runtime_project(&project);
    let mut mixer = DrumAudioMixer::new();
    mixer
        .update(&project, &runtime, source, 48_000, Path::new("."), false)
        .unwrap();
    assert_eq!(mixer.routes.len(), 7);
    let pointers = (
        mixer.left.as_ptr(),
        mixer.right.as_ptr(),
        mixer.frames.as_ptr(),
        mixer.dry.as_ptr(),
    );
    let route_capacity = mixer.routes.capacity();
    let mut left = [0.0; BLOCK];
    let mut right = [0.0; BLOCK];
    let mut elapsed_us = [0_u64; 4_000];
    let started = std::time::Instant::now();
    for (block, elapsed) in elapsed_us.iter_mut().enumerate() {
        let block_started = std::time::Instant::now();
        mixer
            .mix_outputs(&mut left, &mut right, 8, |bus, left, right| {
                for (index, (left, right)) in left.iter_mut().zip(right).enumerate() {
                    let phase = (block * BLOCK + index) as f32
                        * (110.0 + bus as f32 * 41.0)
                        * std::f32::consts::TAU
                        / 48_000.0;
                    *left = phase.sin() * 0.025;
                    *right = phase.cos() * 0.025;
                }
                Ok(())
            })
            .unwrap();
        *elapsed = block_started.elapsed().as_micros() as u64;
        assert!(left.iter().chain(&right).all(|value| value.is_finite()));
        assert_eq!(
            pointers,
            (
                mixer.left.as_ptr(),
                mixer.right.as_ptr(),
                mixer.frames.as_ptr(),
                mixer.dry.as_ptr()
            )
        );
        assert_eq!(mixer.routes.capacity(), route_capacity);
    }
    elapsed_us.sort_unstable();
    let audio_seconds = elapsed_us.len() as f64 * BLOCK as f64 / 48_000.0;
    println!(
        "synthetic_nonzero_audio=true outputs=8 fx_owners=7 reverbs=7 delays=7 buffers_retained=true blocks={} audio_seconds={audio_seconds:.3} wall_ms={} processing_ratio={:.6} block_p50_us={} block_p95_us={} block_max_us={} budget_us={} native_mt=false physical_audio_device=false",
        elapsed_us.len(),
        started.elapsed().as_millis(),
        started.elapsed().as_secs_f64() / audio_seconds,
        elapsed_us[2000],
        elapsed_us[3800],
        elapsed_us[3999],
        BLOCK as u64 * 1_000_000 / 48_000
    );
}

#[test]
#[ignore = "Requires the installed native MT-PowerDrumKit; no editor or SKIP automation"]
fn native_shared_mt_keeps_one_loaded_instance_across_all_pad_taps_and_lane_edits() {
    let path = std::env::var("MT_TEST_PLUGIN").expect("Set MT_TEST_PLUGIN to the installed VST3");
    let directory = tempfile::tempdir().unwrap();
    let (mut project, source, _) = shared_kit();
    // Begin with the ordinary instrument so conversion itself must retain its
    // native instance, including any already completed manual SKIP activation.
    project.tracks.retain(|track| track.id == source);
    let root = project.find_track_mut(source).unwrap();
    root.external_drum_rack = None;
    let reference = root.plugin.as_mut().unwrap();
    reference.path = path;
    reference.state.clear();
    let archived_midi = serde_json::to_vec(&root.clips).unwrap();
    let mut renderer = Renderer::new(project.clone(), directory.path(), 48000).unwrap();
    let instance = renderer
        .tracks
        .iter()
        .find(|track| track.track.id == source)
        .unwrap()
        .plugin
        .as_ref()
        .expect("Installed MT source loaded")
        .instance_id();
    rack::create(&mut project, source).unwrap();
    let bindings = project
        .find_track(source)
        .unwrap()
        .external_drum_rack
        .as_ref()
        .unwrap()
        .bindings
        .clone();
    assert_eq!(bindings.len(), rack::MAIN_PADS.len());
    renderer
        .set_project(project.clone(), directory.path())
        .unwrap();
    let assert_one_instance = |renderer: &Renderer| {
        assert_eq!(
            renderer
                .tracks
                .iter()
                .filter(|track| track.plugin.is_some())
                .count(),
            1
        );
        assert_eq!(
            renderer
                .tracks
                .iter()
                .find(|track| track.track.id == source)
                .unwrap()
                .plugin
                .as_ref()
                .unwrap()
                .instance_id(),
            instance,
            "Pad conversion, tapping and MIDI editing must retain the source instance"
        );
        assert!(
            renderer
                .tracks
                .iter()
                .filter(|track| track.track.id != source)
                .all(|track| {
                    track.plugin.is_none() && track.synth.is_none() && track.audio.is_empty()
                })
        );
    };
    assert_one_instance(&renderer);
    let mut frames = [[0.0; 2]; BLOCK];
    for _ in 0..100 {
        renderer.render(&[], &mut frames).unwrap();
    }
    let before_taps = serde_json::to_vec(&project).unwrap();
    renderer.play();
    let started = std::time::Instant::now();
    let mut longest_block = std::time::Duration::ZERO;
    for index in 0..1000 {
        let binding = &bindings[index % bindings.len()];
        let target = if index % 2 == 0 {
            source
        } else {
            binding.track_id
        };
        renderer.queue_live_note(target, binding.input_note, 0.8, true);
        renderer.queue_live_note(target, binding.input_note, 0.0, false);
        let block_started = std::time::Instant::now();
        renderer.render(&[], &mut frames).unwrap();
        longest_block = longest_block.max(block_started.elapsed());
        assert!(frames.iter().flatten().all(|sample| sample.is_finite()));
        assert_one_instance(&renderer);
    }
    let tap_elapsed = started.elapsed();
    assert_eq!(serde_json::to_vec(&project).unwrap(), before_taps);
    assert_eq!(serde_json::to_vec(&renderer.project).unwrap(), before_taps);
    let snare = bindings
        .iter()
        .find(|binding| binding.input_note == 38)
        .unwrap()
        .track_id;
    for index in 0..20 {
        let ClipContent::Midi { notes } =
            &mut project.find_track_mut(snare).unwrap().clips[0].content
        else {
            panic!("Snare MIDI lane");
        };
        notes[0].velocity = 0.1 + index as f32 * 0.02;
        renderer
            .set_project(project.clone(), directory.path())
            .unwrap();
        assert_one_instance(&renderer);
        renderer.queue_live_note(source, 38, 0.8, true);
        renderer.queue_live_note(source, 38, 0.0, false);
        renderer.render(&[], &mut frames).unwrap();
    }
    rack::ensure_audio_route(&mut project, snare).unwrap();
    project.find_track_mut(snare).unwrap().effects = vec![full_wet_delay(50.0, 0.2)];
    renderer
        .set_project(project.clone(), directory.path())
        .unwrap();
    assert_one_instance(&renderer);
    let mixer = renderer
        .tracks
        .iter()
        .find(|track| track.track.id == source)
        .unwrap()
        .drum_audio
        .as_ref()
        .unwrap();
    let scratch = (
        mixer.left.as_ptr(),
        mixer.right.as_ptr(),
        mixer.frames.as_ptr(),
        mixer.dry.as_ptr(),
    );
    let fx_started = std::time::Instant::now();
    for index in 0..20 {
        let effect = &mut project.find_track_mut(snare).unwrap().effects[0];
        effect.settings = crate::effects::EffectSettings::Delay {
            time_ms: 25.0 + index as f32,
            feedback: 0.2,
            mix: 0.7,
            repeats_low_pass_hz: None,
        };
        renderer
            .set_project(project.clone(), directory.path())
            .unwrap();
        assert_one_instance(&renderer);
        let root = renderer
            .tracks
            .iter()
            .find(|track| track.track.id == source)
            .unwrap();
        let mixer = root.drum_audio.as_ref().unwrap();
        assert_eq!(mixer.routes.len(), 1);
        assert_eq!(
            scratch,
            (
                mixer.left.as_ptr(),
                mixer.right.as_ptr(),
                mixer.frames.as_ptr(),
                mixer.dry.as_ptr()
            )
        );
        assert_eq!(root.plugin.as_ref().unwrap().output_bus_count(), 8);
        renderer.queue_live_note(snare, 38, 0.8, true);
        renderer.queue_live_note(snare, 38, 0.0, false);
        renderer.render(&[], &mut frames).unwrap();
        assert!(frames.iter().flatten().all(|sample| sample.is_finite()));
    }
    let fx_elapsed = fx_started.elapsed();
    let mut fx_block_us = [0_u64; 1_000];
    for (index, elapsed) in fx_block_us.iter_mut().enumerate() {
        let binding = &bindings[index % bindings.len()];
        renderer.queue_live_note(binding.track_id, binding.input_note, 0.8, true);
        renderer.queue_live_note(binding.track_id, binding.input_note, 0.0, false);
        let block_started = std::time::Instant::now();
        renderer.render(&[], &mut frames).unwrap();
        *elapsed = block_started.elapsed().as_micros() as u64;
        assert!(frames.iter().flatten().all(|sample| sample.is_finite()));
        assert_one_instance(&renderer);
    }
    fx_block_us.sort_unstable();
    assert_eq!(
        serde_json::to_vec(&project.find_track(source).unwrap().clips).unwrap(),
        archived_midi
    );
    let peak = renderer
        .tracks
        .iter()
        .find(|track| track.track.id == source)
        .unwrap()
        .source_peak;
    println!(
        "shared_mt_loaded_sources=1 pads={} source_instance_retained=true taps=1000 fx_taps=1000 lane_edits=20 fx_edits=20 scratch_retained=true warmed_tap_ms={} longest_render_block_us={} render_budget_us={} fx_edit_ms={} fx_block_p50_us={} fx_block_p95_us={} fx_block_max_us={} observed_source_peak={peak}; fresh free MT may remain SKIP-gated",
        bindings.len(),
        tap_elapsed.as_millis(),
        longest_block.as_micros(),
        BLOCK as u128 * 1_000_000 / 48_000,
        fx_elapsed.as_millis(),
        fx_block_us[500],
        fx_block_us[950],
        fx_block_us[999],
    );
}
