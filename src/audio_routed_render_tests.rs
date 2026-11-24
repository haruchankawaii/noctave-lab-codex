//! End-to-end routed audio checks using real immutable WAV assets and DSP.
use super::*;
use crate::effects::{AudioEffect, EffectSettings};
use crate::routing::{self, EffectTarget, MixerNode, RoutingDestination, SendTap, SidechainRoute};

fn effect(settings: EffectSettings) -> AudioEffect {
    let mut effect = AudioEffect::new(settings.kind());
    effect.settings = settings;
    effect
}

fn wave_track(
    project: &mut Project,
    directory: &Path,
    name: &str,
    samples: &[[f32; 2]],
    rate: u32,
) -> Uuid {
    let path = directory.join(format!("{name}.wav"));
    let mut writer = hound::WavWriter::create(
        &path,
        hound::WavSpec {
            channels: 2,
            sample_rate: rate,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        },
    )
    .unwrap();
    for frame in samples {
        for sample in frame {
            writer.write_sample(*sample).unwrap();
        }
    }
    writer.finalize().unwrap();
    let track = project.add_track(TrackKind::Audio);
    project.add_recorded_audio(path, track, 0.0, None).unwrap();
    let track = project.find_track_mut(track).unwrap();
    track.gain = 1.0;
    track.pan = 0.0;
    track.armed = false;
    track.monitor = false;
    track.id
}

fn render(project: &Project, directory: &Path, frames: usize, rate: u32) -> Vec<[f32; 2]> {
    let mut renderer = Renderer::new(project.clone(), directory, rate).unwrap();
    renderer.play();
    let mut output = vec![[0.0; 2]; frames];
    renderer.render(&[], &mut output).unwrap();
    output
}

#[test]
fn metalcore_di_signature_tone_reproduces_the_wet_render_and_preserves_the_source_wav() {
    use crate::guitar_tones::{load_signature, metalcore_di, save_signature};
    let dir = tempfile::tempdir().unwrap();
    let rate = 48_000;
    let frames: Vec<_> = (0..12_000)
        .map(|i| {
            let phase = 2.0 * std::f32::consts::PI * 82.41 * i as f32 / rate as f32;
            let envelope = (-(i % 6_000) as f32 / 1_800.0).exp();
            let sample = 0.18 * envelope * (phase.sin() + 0.3 * (3.0 * phase).sin());
            [sample; 2]
        })
        .collect();
    let mut project = Project::new();
    let guitar = wave_track(&mut project, dir.path(), "di", &frames, rate);
    let source = dir.path().join("di.wav");
    let original = std::fs::read(&source).unwrap();
    let dry = render(&project, dir.path(), frames.len(), rate);
    project.find_track_mut(guitar).unwrap().effects = metalcore_di();
    let wet = render(&project, dir.path(), frames.len(), rate);
    assert!(wet.iter().flatten().all(|v| v.is_finite()));
    assert!(wet.iter().flatten().any(|v| v.abs() > 0.01));
    assert!(
        wet.iter()
            .zip(&dry)
            .any(|(a, b)| (a[0] - b[0]).abs() > 0.02)
    );
    let preset = dir.path().join("my-tone.json");
    let rack = &mut project.find_track_mut(guitar).unwrap().effects;
    save_signature(&preset, rack).unwrap();
    *rack = load_signature(&preset).unwrap();
    assert_eq!(render(&project, dir.path(), frames.len(), rate), wet);
    assert_eq!(std::fs::read(&source).unwrap(), original);
}

#[test]
fn actual_wave_insert_then_pre_post_send_and_bus_gain_are_applied_once() {
    let directory = tempfile::tempdir().unwrap();
    let mut project = Project::new();
    project.master_gain = 1.0;
    let track = wave_track(
        &mut project,
        directory.path(),
        "constant",
        &[[0.2, -0.1]; 1024],
        8_000,
    );
    let bus = routing::add_bus(&mut project, "Parallel return").unwrap();
    let source = project.find_track_mut(track).unwrap();
    source.gain = 0.25;
    source
        .effects
        .push(effect(EffectSettings::Gain { gain_db: -6.020_6 }));
    let target = project.routing.find_bus_mut(bus).unwrap();
    target.gain = 0.8;
    target
        .effects
        .push(effect(EffectSettings::Gain { gain_db: -6.020_6 }));
    let send = routing::add_send(&mut project, MixerNode::Track(track), bus).unwrap();
    let original = std::fs::read(directory.path().join("constant.wav")).unwrap();
    for (tap, expected) in [
        (SendTap::PreFader, [0.045, -0.0225]),
        (SendTap::PostFader, [0.03, -0.015]),
    ] {
        let route = project
            .routing
            .track_route_mut_or_default(track)
            .sends
            .iter_mut()
            .find(|route| route.id == send)
            .unwrap();
        route.tap = tap;
        route.gain = 0.5;
        let saved = serde_json::to_value(&project).unwrap();
        let output = render(&project, directory.path(), 1024, 8_000);
        for frame in output {
            assert!((frame[0] - expected[0]).abs() < 1e-6, "{tap:?}: {frame:?}");
            assert!((frame[1] - expected[1]).abs() < 1e-6, "{tap:?}: {frame:?}");
        }
        assert_eq!(serde_json::to_value(&project).unwrap(), saved);
        assert_eq!(
            std::fs::read(directory.path().join("constant.wav")).unwrap(),
            original
        );
    }
}

#[test]
fn compressor_key_is_inaudible_and_silent_connected_key_differs_from_internal_detector() {
    let directory = tempfile::tempdir().unwrap();
    let mut project = Project::new();
    project.master_gain = 1.0;
    let target = wave_track(
        &mut project,
        directory.path(),
        "program",
        &[[0.25, 0.125]; 4096],
        8_000,
    );
    let key = wave_track(
        &mut project,
        directory.path(),
        "detector",
        &[[0.9, 0.9]; 4096],
        8_000,
    );
    routing::set_track_output(&mut project, key, RoutingDestination::None).unwrap();
    let compressor = effect(EffectSettings::Compressor {
        threshold_db: -18.0,
        ratio: 8.0,
        attack_ms: 0.1,
        release_ms: 50.0,
        knee_db: 0.0,
        makeup_db: 0.0,
    });
    let target_effect = EffectTarget {
        node: MixerNode::Track(target),
        effect: compressor.id,
    };
    project
        .find_track_mut(target)
        .unwrap()
        .effects
        .push(compressor);
    let internal = render(&project, directory.path(), 4096, 8_000);
    routing::set_sidechain(
        &mut project,
        SidechainRoute::new(MixerNode::Track(key), target_effect),
    )
    .unwrap();
    let external = render(&project, directory.path(), 4096, 8_000);
    assert!(external[4095][0] < internal[4095][0] * 0.4);
    assert!(external[4095][0] > 0.02);
    for frame in &external {
        assert!((frame[0] - frame[1] * 2.0).abs() < 1e-7);
    }
    project.find_track_mut(key).unwrap().gain = 0.0;
    let silent_key = render(&project, directory.path(), 4096, 8_000);
    assert!(
        silent_key
            .iter()
            .all(|frame| (frame[0] - 0.25).abs() < 1e-7 && (frame[1] - 0.125).abs() < 1e-7)
    );
    assert!(silent_key[4095][0] > internal[4095][0] * 1.5);
    project.find_track_mut(key).unwrap().gain = 1.0;
    project.find_track_mut(target).unwrap().muted = true;
    let only_detector = render(&project, directory.path(), 4096, 8_000);
    assert!(
        only_detector.iter().flatten().all(|sample| *sample == 0.0),
        "A detector-only track must never be mixed into Master"
    );
}

#[test]
fn nested_bus_delay_tails_reach_master_and_terminal_analysis_capture() {
    let directory = tempfile::tempdir().unwrap();
    let mut project = Project::new();
    project.master_gain = 1.0;
    let mut pulse = [[0.0; 2]; 64];
    pulse[0] = [0.4, 0.2];
    let source = wave_track(&mut project, directory.path(), "impulse", &pulse, 8_000);
    let first = routing::add_bus(&mut project, "Delay one").unwrap();
    let second = routing::add_bus(&mut project, "Delay two").unwrap();
    routing::set_track_output(&mut project, source, RoutingDestination::Bus(first)).unwrap();
    routing::set_bus_output(&mut project, first, RoutingDestination::Bus(second)).unwrap();
    project
        .routing
        .find_bus_mut(first)
        .unwrap()
        .effects
        .push(effect(EffectSettings::Delay {
            time_ms: 1_500.0,
            feedback: 0.0,
            mix: 1.0,
            repeats_low_pass_hz: None,
        }));
    project
        .routing
        .find_bus_mut(second)
        .unwrap()
        .effects
        .push(effect(EffectSettings::Delay {
            time_ms: 1_000.0,
            feedback: 0.0,
            mix: 1.0,
            repeats_low_pass_hz: None,
        }));
    let mut renderer = Renderer::new(project.clone(), directory.path(), 8_000).unwrap();
    assert!(effect_render_tail_frames(&renderer) >= 20_000);
    renderer.play();
    let mut output = vec![[0.0; 2]; 22_000];
    renderer.render(&[], &mut output).unwrap();
    assert!(
        output[..20_000]
            .iter()
            .flatten()
            .all(|sample| sample.abs() < 1e-7)
    );
    assert!(
        output[20_000..]
            .iter()
            .flatten()
            .any(|sample| sample.abs() > 0.1)
    );
    let mut streams = HashMap::<Option<Uuid>, Vec<[f32; 2]>>::new();
    analyze_mix_audio(
        &project,
        directory.path(),
        [0.0, project.playback_clip_end_beats()],
        8_000,
        &AtomicBool::new(false),
        |id, offset, frames| {
            let stream = streams.entry(id).or_default();
            assert_eq!(stream.len() as u64, offset);
            stream.extend_from_slice(frames);
        },
    )
    .unwrap();
    assert_eq!(
        streams.len(),
        2,
        "Only the terminal bus and Master are analysis channels"
    );
    assert_eq!(streams[&Some(second)], streams[&None]);
    assert!(streams[&None].len() >= pulse.len() + 20_000);
    assert!(
        streams[&None][20_000..]
            .iter()
            .flatten()
            .any(|sample| sample.abs() > 0.1)
    );
}

#[test]
fn bus_fader_pan_update_preserves_a_pending_native_delay_tail_and_transport() {
    let directory = tempfile::tempdir().unwrap();
    let mut project = Project::new();
    project.master_gain = 1.0;
    let mut pulse = [[0.0; 2]; 64];
    pulse[0] = [0.4, 0.4];
    let source = wave_track(
        &mut project,
        directory.path(),
        "pending-pulse",
        &pulse,
        8_000,
    );
    let bus = routing::add_bus(&mut project, "Delay return").unwrap();
    routing::set_track_output(&mut project, source, RoutingDestination::Bus(bus)).unwrap();
    project
        .routing
        .find_bus_mut(bus)
        .unwrap()
        .effects
        .push(effect(EffectSettings::Delay {
            time_ms: 50.0,
            feedback: 0.0,
            mix: 1.0,
            repeats_low_pass_hz: None,
        }));
    let mut renderer = Renderer::new(project.clone(), directory.path(), 8_000).unwrap();
    renderer.play();
    renderer.render(&[], &mut [[0.0; 2]; 128]).unwrap();
    let position = renderer.position;
    let group = project.routing.find_bus_mut(bus).unwrap();
    group.gain = 0.5;
    group.pan = 0.5;
    renderer.set_project(project, directory.path()).unwrap();
    assert_eq!(renderer.position, position);
    let mut output = [[0.0; 2]; 512];
    renderer.render(&[], &mut output).unwrap();
    let delayed = output
        .iter()
        .find(|frame| frame[1] > 0.15)
        .expect("Control edit must retain the already queued echo");
    assert!((delayed[0] - 0.1).abs() < 1e-5);
    assert!((delayed[1] - 0.2).abs() < 1e-5);
}

#[test]
fn live_monitor_input_traverses_bus_rack_and_faders_once_and_respects_mute() {
    let mut project = Project::new();
    project.master_gain = 1.0;
    let track = project.add_track(TrackKind::Audio);
    let source = project.find_track_mut(track).unwrap();
    source.armed = true;
    source.monitor = true;
    source.audio_input = Some(AudioInputSource::Mono2);
    source.gain = 0.5;
    source.pan = -0.5;
    let bus = routing::add_bus(&mut project, "Monitored group").unwrap();
    routing::set_track_output(&mut project, track, RoutingDestination::Bus(bus)).unwrap();
    let group = project.routing.find_bus_mut(bus).unwrap();
    group.gain = 0.8;
    group
        .effects
        .push(effect(EffectSettings::Gain { gain_db: -6.020_6 }));
    assert_eq!(
        direct_monitoring::matrix(&project, AudioInputSource::Stereo),
        [[0.0; 2]; 2]
    );
    let mut renderer = Renderer::new(project.clone(), Path::new("."), 8_000).unwrap();
    renderer.direct_monitoring = true;
    let input = [[0.8, 0.2]; BLOCK];
    let mut output = [[0.0; 2]; BLOCK];
    renderer.render(&input, &mut output).unwrap();
    assert!(
        output
            .iter()
            .all(|frame| (frame[0] - 0.04).abs() < 1e-6 && (frame[1] - 0.02).abs() < 1e-6)
    );
    project.routing.find_bus_mut(bus).unwrap().muted = true;
    renderer.set_project(project, Path::new(".")).unwrap();
    renderer.render(&input, &mut output).unwrap();
    assert!(output.iter().flatten().all(|sample| *sample == 0.0));
}

#[test]
fn freeze_remains_before_routing_and_nested_bus_fx_are_applied_once_on_playback() {
    let directory = tempfile::tempdir().unwrap();
    let rate = 8_000;
    let mut project = Project::new();
    project.master_gain = 0.8;
    let samples: Vec<_> = (0..1280)
        .map(|frame| {
            let sample = (frame as f32 * 173.0 * std::f32::consts::TAU / rate as f32).sin() * 0.2;
            [sample, sample * 0.5]
        })
        .collect();
    let track = wave_track(
        &mut project,
        directory.path(),
        "freeze-source",
        &samples,
        rate,
    );
    let source = project.find_track_mut(track).unwrap();
    source.gain = 0.7;
    source.pan = 0.2;
    source
        .effects
        .push(effect(EffectSettings::Gain { gain_db: 6.020_6 }));
    let first = routing::add_bus(&mut project, "Serial delay").unwrap();
    let second = routing::add_bus(&mut project, "Serial gain").unwrap();
    routing::set_track_output(&mut project, track, RoutingDestination::Bus(first)).unwrap();
    routing::set_bus_output(&mut project, first, RoutingDestination::Bus(second)).unwrap();
    project
        .routing
        .find_bus_mut(first)
        .unwrap()
        .effects
        .push(effect(EffectSettings::Delay {
            time_ms: 10.0,
            feedback: 0.2,
            mix: 0.35,
            repeats_low_pass_hz: None,
        }));
    project
        .routing
        .find_bus_mut(second)
        .unwrap()
        .effects
        .push(effect(EffectSettings::Gain { gain_db: -6.020_6 }));
    project
        .master_effects
        .push(effect(EffectSettings::Saturation {
            drive_db: 3.0,
            mix: 0.25,
        }));
    let original_project = serde_json::to_value(&project).unwrap();
    let original_wave = std::fs::read(directory.path().join("freeze-source.wav")).unwrap();

    let reference_path = directory.path().join("unrouted-reference-cache.wav");
    let cache_path = directory.path().join("routed-source-cache.wav");
    let mut reference = project.clone();
    reference.routing = Default::default();
    render_track_cache(&reference, directory.path(), &reference_path, rate).unwrap();
    render_track_cache(&project, directory.path(), &cache_path, rate).unwrap();
    let reference_wave = load_wave(&reference_path).unwrap();
    let cache_wave = load_wave(&cache_path).unwrap();
    assert_eq!(
        cache_wave.samples, reference_wave.samples,
        "Freeze must exclude source faders, track/Master FX, and every mixer bus/send"
    );
    assert!(
        cache_wave
            .samples
            .iter()
            .flatten()
            .any(|sample| sample.abs() > 0.15)
    );

    let mut frozen_project = project.clone();
    let signature = frozen_project.render_signature(frozen_project.find_track(track).unwrap());
    frozen_project.find_track_mut(track).unwrap().render_cache =
        Some(crate::model::TrackRenderCache {
            path: cache_path.to_string_lossy().into_owned(),
            signature,
            length_beats: frozen_project.beat_at_seconds(cache_wave.duration_seconds()),
            storage: crate::cache::CacheStorage::Persistent,
        });
    let mut frozen = Renderer::new(frozen_project, directory.path(), rate).unwrap();
    assert!(frozen.tracks[0].frozen);
    frozen.play();
    let mut actual = vec![[0.0; 2]; 4096];
    frozen.render(&[], &mut actual).unwrap();
    let expected = render(&project, directory.path(), actual.len(), rate);
    let error = actual
        .iter()
        .flatten()
        .zip(expected.iter().flatten())
        .map(|(actual, expected)| (actual - expected).abs())
        .fold(0.0_f32, f32::max);
    assert!(
        error < 1e-6,
        "Frozen playback applied a routed bus effect twice: {error}"
    );
    assert!(actual.iter().flatten().any(|sample| sample.abs() > 0.05));

    // A detector-only/no-output source must still produce its dry cache. An
    // unrelated unavailable bus insert must not be loaded by isolated Freeze.
    let mut disconnected = project.clone();
    routing::set_track_output(&mut disconnected, track, RoutingDestination::None).unwrap();
    let unused = routing::add_bus(&mut disconnected, "Unrelated missing effect").unwrap();
    disconnected
        .routing
        .find_bus_mut(unused)
        .unwrap()
        .effects
        .push(AudioEffect::vst3(crate::model::PluginRef {
            path: directory
                .path()
                .join("unavailable-effect.vst3")
                .to_string_lossy()
                .into_owned(),
            class_id: "00112233445566778899AABBCCDDEEFF".into(),
            name: "Unused missing effect".into(),
            state: Vec::new(),
            parameters: Default::default(),
        }));
    let disconnected_before = serde_json::to_value(&disconnected).unwrap();
    let disconnected_path = directory.path().join("no-output-source-cache.wav");
    render_track_cache(&disconnected, directory.path(), &disconnected_path, rate).unwrap();
    assert_eq!(
        load_wave(&disconnected_path).unwrap().samples,
        reference_wave.samples
    );
    assert_eq!(
        serde_json::to_value(&disconnected).unwrap(),
        disconnected_before
    );
    assert_eq!(serde_json::to_value(&project).unwrap(), original_project);
    assert_eq!(
        std::fs::read(directory.path().join("freeze-source.wav")).unwrap(),
        original_wave
    );
}
