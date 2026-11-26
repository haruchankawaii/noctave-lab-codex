use super::*;

fn wait(app: &mut App) {
    let deadline = Instant::now() + Duration::from_secs(15);
    while !app.jobs.is_empty() {
        assert!(
            Instant::now() < deadline,
            "Worker did not finish: {}",
            app.message
        );
        app.events();
        std::thread::sleep(Duration::from_millis(2));
    }
}
fn owned(app: &mut App, storage: cache::CacheStorage) -> (Uuid, PathBuf) {
    let id = app.ui.project.add_track(TrackKind::Midi);
    let track = app.ui.project.find_track_mut(id).unwrap();
    track.clips.push(Clip::midi(
        "Bass",
        0.0,
        4.0,
        vec![Note {
            pitch: 36,
            start_beat: 0.0,
            length_beats: 1.0,
            velocity: 0.7,
            string_position: None,
        }],
    ));
    let signature = app
        .ui
        .project
        .render_signature(app.ui.project.find_track(id).unwrap());
    let mut store = cache::CacheStore::open(&app.directory, app.cache_runtime.session).unwrap();
    let allocation = store.allocate(storage).unwrap();
    let mut writer = hound::WavWriter::create(
        &allocation.path,
        hound::WavSpec {
            channels: 2,
            sample_rate: 48_000,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        },
    )
    .unwrap();
    for _ in 0..64 {
        writer.write_sample(0.1_f32).unwrap();
    }
    writer.finalize().unwrap();
    let record = store.register(&allocation, &signature).unwrap();
    app.ui.project.find_track_mut(id).unwrap().render_cache = Some(TrackRenderCache {
        path: record.path.to_string_lossy().into_owned(),
        signature,
        length_beats: 4.0,
        storage,
    });
    app.cache_runtime.usage = usage(&store);
    app.cache_runtime.inspected = true;
    (id, record.path)
}
fn source_clip(path: &Path) -> Clip {
    Clip {
        id: Uuid::new_v4(),
        name: "Immutable source".into(),
        start_beat: 0.0,
        length_beats: 4.0,
        source_offset_beats: 0.0,
        source_clip: None,
        audio_edit: Default::default(),
        warp_source: None,
        midi_controls: Vec::new(),
        locked: false,
        content: ClipContent::Audio {
            path: path.to_string_lossy().into_owned(),
            peaks: Vec::new(),
            source_duration_seconds: 1.0,
        },
    }
}

#[test]
fn save_promotes_session_cache_and_close_expires_only_temporary_derived_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = crate::tests::offline_app(dir.path());
    let path = dir.path().join("session.noctave.json");
    app.ui.project_path = Some(path.clone());
    let (id, temporary) = owned(&mut app, cache::CacheStorage::Session);
    let original_bytes = std::fs::read(&temporary).unwrap();
    let clip_id = app.ui.project.find_track(id).unwrap().clips[0].id;
    app.ui.checkpoint();
    app.save_now(path.clone());
    assert!(app.cache_runtime.maintenance);
    wait(&mut app);
    let saved = Project::load(&path).unwrap();
    let c = saved.find_track(id).unwrap().render_cache.as_ref().unwrap();
    assert_eq!(c.storage, cache::CacheStorage::Persistent);
    let persistent = Project::resolve_audio_path(&c.path, dir.path());
    assert_ne!(persistent, temporary);
    assert_eq!(std::fs::read(&persistent).unwrap(), original_bytes);
    assert_eq!(saved.find_track(id).unwrap().clips[0].id, clip_id);
    assert!(
        temporary.is_file(),
        "Undo still refers to the session render"
    );
    assert!(!app.cache_close_ready());
    wait(&mut app);
    assert!(app.cache_close_ready());
    assert!(!temporary.exists());
    assert!(persistent.exists());
    assert!(saved.validate().is_ok());
}

#[test]
fn explicit_cleanup_protects_undo_and_audio_sources_then_reclaims_only_unused_owned_files() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = crate::tests::offline_app(dir.path());
    let (id, referenced) = owned(&mut app, cache::CacheStorage::Session);
    let (_, unused) = owned(&mut app, cache::CacheStorage::Session);
    app.ui.project.tracks.retain(|t| t.id == id);
    app.ui.checkpoint();
    app.ui.project.find_track_mut(id).unwrap().render_cache = None;
    let audio_id = app.ui.project.add_track(TrackKind::Audio);
    app.ui
        .project
        .find_track_mut(audio_id)
        .unwrap()
        .clips
        .push(source_clip(&referenced));
    let source_bytes = std::fs::read(&referenced).unwrap();
    app.clean_cache();
    wait(&mut app);
    assert_eq!(std::fs::read(&referenced).unwrap(), source_bytes);
    assert!(!unused.exists());
    assert!(!app.cache_close_ready());
    wait(&mut app);
    assert!(
        referenced.exists(),
        "Imported source survives normal close even inside owned cache storage"
    );
}

#[test]
fn missing_and_tampered_owned_caches_recover_to_live_without_touching_midi() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = crate::tests::offline_app(dir.path());
    let (id, path) = owned(&mut app, cache::CacheStorage::Persistent);
    let midi = app.ui.project.find_track(id).unwrap().clips.clone();
    std::fs::write(&path, b"changed by external application").unwrap();
    app.inspect_cache();
    wait(&mut app);
    assert!(
        app.ui
            .project
            .find_track(id)
            .unwrap()
            .render_cache
            .is_none()
    );
    assert_eq!(
        serde_json::to_value(&app.ui.project.find_track(id).unwrap().clips).unwrap(),
        serde_json::to_value(&midi).unwrap()
    );
    assert_eq!(
        std::fs::read(path).unwrap(),
        b"changed by external application"
    );
    assert!(!app.ui.dirty);
}

#[test]
fn cancelled_stale_completion_never_adopts_or_changes_dirty_state() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = crate::tests::offline_app(dir.path());
    let (id, path) = owned(&mut app, cache::CacheStorage::Session);
    let signature = app
        .ui
        .project
        .find_track(id)
        .unwrap()
        .render_cache
        .as_ref()
        .unwrap()
        .signature
        .clone();
    app.ui.project.find_track_mut(id).unwrap().render_cache = None;
    let store = cache::CacheStore::open(dir.path(), app.cache_runtime.session).unwrap();
    let record = store
        .records()
        .iter()
        .find(|r| r.path == path)
        .unwrap()
        .clone();
    drop(store);
    app.freezing.insert(id);
    app.finish_cache_render(
        app.cache_runtime.session,
        app.ui.project.id,
        id,
        signature,
        None,
        true,
        true,
        Some(record),
        app.cache_runtime.usage,
        Ok(4.0),
    );
    assert!(
        app.ui
            .project
            .find_track(id)
            .unwrap()
            .render_cache
            .is_none()
    );
    assert!(!app.ui.dirty);
    assert!(path.exists());
}

#[test]
fn raw_midi_input_and_open_editors_cancel_queued_background_work() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = crate::tests::offline_app(dir.path());
    let id = app.ui.project.add_track(TrackKind::Midi);
    let cancel = Arc::new(AtomicBool::new(false));
    app.cache_runtime.active = Some(AutoRender {
        job: cache::AutoFreezeJob::Track {
            track_id: id,
            signature: "test".into(),
        },
        cancel: cancel.clone(),
    });
    app.note_at(id, 36, 0.7, true, None, NoteSource::Midi(0));
    assert!(cancel.load(Ordering::Relaxed));
    app.cache_runtime.open_editors.insert(id);
    assert!(!app.auto_track_safe(id));
    assert!(app.cache_busy());
}

#[test]
fn routed_freeze_worker_retains_saved_routes_and_other_tracks_while_rendering_only_dry_native_midi()
{
    use noctave_lab::effects::{AudioEffect, EffectKind};
    use noctave_lab::routing::{self, EffectTarget, MixerNode, RoutingDestination, SidechainRoute};
    let dir = tempfile::tempdir().unwrap();
    let mut app = crate::tests::offline_app(dir.path());
    app.settings.sample_rate = 8_000;
    let id = app.ui.project.add_track(TrackKind::Midi);
    let key = app.ui.project.add_track(TrackKind::Audio);
    let track = app.ui.project.find_track_mut(id).unwrap();
    track.native_instrument = Some(noctave_lab::synth::NativeInstrument::Synth(
        noctave_lab::synth::SynthPreset::WarmKeys.settings(),
    ));
    track.gain = 0.1;
    track.pan = -0.5;
    track.effects.push(AudioEffect::new(EffectKind::Reverb));
    track.clips.push(Clip::midi(
        "Source",
        0.0,
        1.0,
        vec![Note {
            pitch: 60,
            start_beat: 0.0,
            length_beats: 0.25,
            velocity: 0.7,
            string_position: None,
        }],
    ));
    let bus = routing::add_bus(&mut app.ui.project, "Unavailable return").unwrap();
    routing::set_track_output(&mut app.ui.project, id, RoutingDestination::Bus(bus)).unwrap();
    let missing = AudioEffect::vst3(model::PluginRef {
        path: dir
            .path()
            .join("must-not-load.vst3")
            .to_string_lossy()
            .into_owned(),
        class_id: "00112233445566778899AABBCCDDEEFF".into(),
        name: "Excluded cache effect".into(),
        state: vec![3, 8, 2],
        parameters: Default::default(),
    });
    app.ui
        .project
        .routing
        .find_bus_mut(bus)
        .unwrap()
        .effects
        .push(missing.clone());
    app.ui.project.master_effects.push(missing);
    let compressor = AudioEffect::new(EffectKind::Compressor);
    let target = EffectTarget {
        node: MixerNode::Master,
        effect: compressor.id,
    };
    app.ui.project.master_effects.push(compressor);
    routing::set_sidechain(
        &mut app.ui.project,
        SidechainRoute::new(MixerNode::Track(key), target),
    )
    .unwrap();
    app.ui.project.validate().unwrap();
    let original = serde_json::to_value(&app.ui.project).unwrap();
    let mut isolated_reference = app.ui.project.clone();
    isolated_reference.routing = Default::default();
    isolated_reference.tracks.retain(|track| track.id == id);
    isolated_reference.prune_raw_ideas();
    let reference_path = dir.path().join("dry-reference.wav");
    audio::render_track_cache(&isolated_reference, dir.path(), &reference_path, 8_000).unwrap();
    let expected = model::load_wave(reference_path).unwrap();
    app.start_cache_render_region(id, None, false);
    assert!(app.freezing.contains(&id));
    wait(&mut app);
    let cache = app
        .ui
        .project
        .find_track(id)
        .unwrap()
        .render_cache
        .as_ref()
        .unwrap_or_else(|| panic!("Routed Freeze failed: {}", app.message));
    let actual = model::load_wave(&cache.path).unwrap();
    assert_eq!(actual.samples, expected.samples);
    assert!(
        actual
            .samples
            .iter()
            .flatten()
            .any(|value| value.abs() > 0.001)
    );
    let mut preserved = app.ui.project.clone();
    preserved.find_track_mut(id).unwrap().render_cache = None;
    assert_eq!(serde_json::to_value(&preserved).unwrap(), original);
}

#[test]
#[ignore = "Requires DAW_TEST_VST3 pointing to an installed VST3 instrument"]
fn native_idle_auto_freeze_renders_owned_session_cache_without_editorial_undo() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = crate::tests::offline_app(dir.path());
    let path = std::env::var("DAW_TEST_VST3").expect("Set DAW_TEST_VST3");
    let descriptor = plugins::probe_descriptors(Path::new(&path))
        .unwrap()
        .into_iter()
        .find(|p| p.is_instrument())
        .unwrap();
    let id = app.ui.project.add_track(TrackKind::Midi);
    let track = app.ui.project.find_track_mut(id).unwrap();
    track.plugin = Some(model::PluginRef {
        path,
        class_id: descriptor.class_id,
        name: descriptor.name,
        state: Vec::new(),
        parameters: Default::default(),
    });
    track.clips.push(Clip::midi(
        "Idle bass",
        0.0,
        2.0,
        vec![Note {
            pitch: 36,
            start_beat: 0.0,
            length_beats: 1.0,
            velocity: 0.7,
            string_position: None,
        }],
    ));
    app.ui.selected_track = None;
    app.ui.project.cache_settings.enabled = true;
    app.ui.project.cache_settings.idle_seconds = 5;
    app.cache_runtime.inspected = true;
    app.cache_runtime.planner.observe(&app.ui.project, None, 0);
    app.cache_runtime.epoch = Instant::now() - Duration::from_secs(10);
    app.cache_runtime.last_activity = Instant::now() - Duration::from_secs(10);
    app.cache_runtime.last_poll = Instant::now() - Duration::from_secs(1);
    let before = serde_json::to_value(&app.ui.project).unwrap();
    app.tick_cache();
    assert!(app.freezing.contains(&id));
    wait(&mut app);
    let cache = app
        .ui
        .project
        .find_track(id)
        .unwrap()
        .render_cache
        .as_ref()
        .unwrap();
    assert_eq!(cache.storage, cache::CacheStorage::Session);
    assert!(load_wave_for_test(&cache.path));
    assert!(!app.ui.dirty);
    app.ui.project.find_track_mut(id).unwrap().render_cache = None;
    assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), before);
}
fn load_wave_for_test(path: &str) -> bool {
    model::load_wave(path)
        .unwrap()
        .samples
        .iter()
        .flatten()
        .any(|v| v.abs() > 0.001)
}

#[test]
fn auto_freeze_clip_granularity_renders_and_preserves_untouched_clips() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = crate::tests::offline_app(dir.path());
    let id = app.ui.project.add_track(TrackKind::Midi);
    let track = app.ui.project.find_track_mut(id).unwrap();
    track.native_instrument = Some(noctave_lab::synth::NativeInstrument::Synth(Default::default()));
    track.clips.push(Clip::midi(
        "Clip A",
        0.0,
        1.0,
        vec![Note {
            pitch: 60,
            start_beat: 0.0,
            length_beats: 0.5,
            velocity: 0.8,
            string_position: None,
        }],
    ));
    track.clips.push(Clip::midi(
        "Clip B",
        4.0,
        1.0,
        vec![Note {
            pitch: 64,
            start_beat: 0.0,
            length_beats: 0.5,
            velocity: 0.8,
            string_position: None,
        }],
    ));
    let clip_a_id = track.clips[0].id;
    let clip_b_id = track.clips[1].id;
    app.ui.selected_track = None;
    app.ui.project.cache_settings.enabled = true;
    app.ui.project.cache_settings.idle_seconds = 5;
    app.ui.project.cache_settings.granularity = cache::CacheGranularity::Clip;
    app.cache_runtime.inspected = true;
    app.cache_runtime.planner.observe(&app.ui.project, None, 0);
    app.cache_runtime.epoch = Instant::now() - Duration::from_secs(10);
    app.cache_runtime.last_activity = Instant::now() - Duration::from_secs(10);

    app.cache_runtime.last_poll = Instant::now() - Duration::from_secs(1);
    app.tick_cache();
    assert!(app.freezing.contains(&id));
    wait(&mut app);
    assert_eq!(
        app.ui.project.find_track(id).unwrap().region_caches.len(),
        1
    );

    // Freeze second clip cleanly in the next idle poll cycle.
    app.cache_runtime.last_poll = Instant::now() - Duration::from_secs(1);
    app.tick_cache();
    assert!(app.freezing.contains(&id));
    wait(&mut app);
    let track_after = app.ui.project.find_track(id).unwrap();
    assert_eq!(track_after.region_caches.len(), 2);
    for rc in &track_after.region_caches {
        assert!(load_wave_for_test(&rc.path));
    }
    let summary = app.cache_status().region_summaries.get(&id).cloned();
    assert_eq!(summary.as_deref(), Some("2/2 clips frozen"));

    // Edit Clip A only: Clip B's frozen region cache remains valid!
    if let ClipContent::Midi { notes } = &mut app.ui.project.find_track_mut(id).unwrap().clips[0].content {
        notes[0].pitch = 67;
    }
    let track_ref = app.ui.project.find_track(id).unwrap();
    let valid_ids: Vec<_> = app
        .ui
        .project
        .valid_region_caches(track_ref)
        .into_iter()
        .map(|rc| rc.region_id)
        .collect();
    assert_eq!(valid_ids, vec![clip_b_id]);
    assert!(!valid_ids.contains(&clip_a_id));
}
