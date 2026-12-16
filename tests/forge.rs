use noctave_lab::{
    dsp::EffectChain,
    effects::{AudioEffect, EffectKind, EffectSettings},
};
#[test]
fn guitar_rig_is_editable_serializable_and_bypassable() {
    let mut e = AudioEffect::new(EffectKind::Forge);
    let EffectSettings::Forge { patch, .. } = &mut e.settings else {
        unreachable!()
    };
    **patch = noctave_forge::factory()[320].patch;
    patch.put(6, 91.);
    let json = serde_json::to_vec(&e).unwrap();
    assert_eq!(e, serde_json::from_slice(&json).unwrap());
    let mut rack = EffectChain::new(48000);
    let mut input = [[0.0; 2]; 512];
    for (i, x) in input.iter_mut().enumerate() {
        *x = [0.16 * (i as f32 * 0.07).sin(); 2]
    }
    let dry = input;
    rack.update(&[e.clone()]);
    rack.process(&mut input);
    assert!(input.iter().flatten().all(|v| v.is_finite()));
    assert!(input.iter().flatten().any(|v| v.abs() > 0.005));
    assert_ne!(dry, input);
    e.enabled = false;
    rack.update(&[e]);
    input = dry;
    rack.process(&mut input);
    assert_eq!(input, dry);
}
#[test]
#[ignore = "Set FORGE_BUNDLE and FORGE_DI to built VST3 and 48k mono guitar fixture"]
fn guitar_recording_through_vst() {
    use noctave_lab::plugins::{PluginEffect, probe_descriptors};
    let path = std::path::PathBuf::from(std::env::var_os("FORGE_BUNDLE").unwrap());
    let d = probe_descriptors(&path)
        .unwrap()
        .into_iter()
        .find(|d| d.name == "Noctave Forge" && d.is_effect())
        .unwrap();
    let mut plug = PluginEffect::load(&d, 48000., 256).unwrap();
    let params = plug.parameters().unwrap();
    assert_eq!(params.len(), noctave_forge::N);
    assert_eq!(params.iter().find(|p| p.id == 0).unwrap().step_count, 479);
    assert!(plug.has_native_editor());
    let mut wav = hound::WavReader::open(std::env::var_os("FORGE_DI").unwrap()).unwrap();
    assert_eq!(wav.spec().sample_rate, 48000);
    let dry: Vec<_> = wav
        .samples::<i16>()
        .take(24000)
        .map(|s| [s.unwrap() as f32 / 32768.; 2])
        .collect();
    let mut prints = vec![];
    for i in [0usize, 180, 320, 342, 400] {
        plug.set_parameter(0, i as f64 / 479.).unwrap();
        let mut frames = dry.clone();
        for (b, block) in frames.chunks_mut(256).enumerate() {
            plug.process(
                block,
                None,
                120.,
                (256 * b) as i64,
                b as f64 * 256. / 24000.,
                true,
            )
            .unwrap();
        }
        assert!(frames.iter().flatten().all(|v| v.is_finite()));
        assert_ne!(frames, dry);
        assert!(frames.iter().flatten().any(|v| v.abs() > 0.001));
        assert!(!prints.contains(&frames));
        if i == 0 {
            let mut native = EffectChain::new(48000);
            native.update(&[AudioEffect::new(EffectKind::Forge)]);
            let mut compare = dry.clone();
            for block in compare.chunks_mut(256) {
                native.process(block);
            }
            let delta = compare
                .iter()
                .flatten()
                .zip(frames.iter().flatten())
                .map(|(a, b)| (a - b).abs())
                .fold(0f32, f32::max);
            assert!(delta < 0.0001, "Native/VST difference {delta}");
        }
        prints.push(frames);
        let state = plug.save_state().unwrap();
        assert!(!state.is_empty());
        plug.load_state(&state).unwrap();
        let p = plug.parameters().unwrap();
        assert!((p.iter().find(|p| p.id == 0).unwrap().value * 479. - i as f64).abs() < 0.01);
    }
    if std::env::var_os("FORGE_EDITOR_TEST").is_some() {
        for _ in 0..2 {
            plug.open_editor().unwrap();
            std::thread::sleep(std::time::Duration::from_millis(550));
            plug.service_editor().unwrap();
            assert!(plug.editor_is_open());
            plug.close_editor();
            assert!(!plug.editor_is_open());
        }
    }
}

// All assets are embedded by value. Test with a stereo cabinet whose
// nonzero taps straddle the partition boundary, and a real imported NAM.
fn rig_with_assets() -> (noctave_forge::Patch, noctave_forge::Assets) {
    use noctave_forge::*;
    let mut file = std::io::Cursor::new(Vec::new());
    let mut wav = hound::WavWriter::new(
        &mut file,
        hound::WavSpec {
            channels: 2,
            sample_rate: 48000,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        },
    )
    .unwrap();
    for n in 0..700 {
        for ch in 0..2 {
            let v: f32 = if n == 2 + ch * 3 {
                0.85
            } else if n == 210 + ch * 5 {
                -0.35
            } else {
                0.
            };
            wav.write_sample(v).unwrap();
        }
    }
    wav.finalize().unwrap();
    let ir = Attachment::from_ir(file.into_inner(), "Twin cabinet").unwrap();
    let nam = Attachment::load(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("plugins/noctave-forge/library/riffsmith-distorted.nam"),
        true,
    )
    .unwrap();
    let mut p = factory()[340].patch;
    p.put(IR_A, 7.);
    p.put(NAM, 1.);
    p.put(NAM_CAB, 1.);
    p.put(13, 0.);
    p.put(17, 26.);
    p.put(DROP, 5.);
    (
        p,
        Assets {
            ir: [Some(ir), None],
            capture: Capture::File(nam),
            midi: {let mut map=MidiMap::default(); map.assign(17,67); map},
        },
    )
}

fn render_native(
    p: noctave_forge::Patch,
    files: &noctave_forge::Assets,
    rate: u32,
    dry: &[[f32; 2]],
) -> (usize, Vec<[f32; 2]>) {
    let mut fx = AudioEffect::new(EffectKind::Forge);
    fx.settings = EffectSettings::Forge {
        patch: Box::new(p),
        files: Box::new(files.clone()),
    };
    let json = serde_json::to_vec(&fx).unwrap();
    let loaded: AudioEffect = serde_json::from_slice(&json).unwrap();
    assert_eq!(fx, loaded);
    loaded.settings.validate().unwrap();
    let mut chain = EffectChain::new(rate);
    chain.update(&[loaded]);
    let mut out = dry.to_vec();
    for block in out.chunks_mut(73) {
        chain.process(block);
    }
    (chain.latency_frames(), out)
}

#[test]
fn portable_neural_and_ir_project_restores_both_paths_and_latency() {
    use noctave_forge::*;
    let (p, files) = rig_with_assets();
    let rate = 44100;
    let mut dry = dry_take(3, rate);
    dry.truncate(6200);
    let (latency, out) = render_native(p, &files, rate, &dry);
    assert_eq!(latency, 32);
    let mut engine = Engine::new(rate as f32);
    engine.set_assets(&files).unwrap();
    engine.set_patch(p);
    engine.reset();
    let mut expected = dry;
    engine.process(&mut expected);
    let diff = out
        .iter()
        .flatten()
        .zip(expected.iter().flatten())
        .map(|(a, b)| (a - b).abs())
        .fold(0f32, f32::max);
    assert!(diff < 1e-5, "cold restore mismatch {diff}");
    assert!(out.iter().any(|x| (x[0] - x[1]).abs() > 1e-4));
    let old = serde_json::json!({"type":"Forge","patch":&p.0[..LEGACY]});
    let settings = serde_json::from_value::<EffectSettings>(old).unwrap();
    let EffectSettings::Forge { files, patch } = settings else {
        unreachable!()
    };
    assert!(files.empty());
    assert_eq!(patch.ix(NAM), 0);
}

#[test]
fn guitar_audition_worker_rejects_invalid_take_and_plays_a_clean_di() {
    use noctave_lab::audition::{self, Sound};
    let sound = |take| Sound::Forge {
        take,
        patch: Box::new(noctave_forge::Patch::defaults()),
        files: Box::default(),
    };
    assert!(audition::render(sound(noctave_forge::TAKES.len()), None, 48000).is_err());
    let preview = audition::render(sound(0), None, 8000).unwrap();
    assert_eq!(preview.sample_rate, 8000);
}

#[test]
#[ignore = "Set FORGE_BUNDLE to the release VST3"]
fn portable_capture_matches_native_and_vst3_offline() {
    use noctave_lab::plugins::{PluginEffect, probe_descriptors};
    let path = std::path::PathBuf::from(std::env::var_os("FORGE_BUNDLE").unwrap());
    let d = probe_descriptors(&path)
        .unwrap()
        .into_iter()
        .find(|d| d.name == "Noctave Forge" && d.is_effect())
        .unwrap();
    let (p, files) = rig_with_assets();
    let mut bytes = b"NFORGE02".to_vec();
    for v in p.0 {
        bytes.extend_from_slice(&v.to_le_bytes())
    }
    let payload = serde_json::to_vec(&files).unwrap();
    bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&payload);
    for rate in [44100, 48000] {
        let mut plugin = PluginEffect::load(&d, rate as f64, 256).unwrap();
        plugin.load_state(&bytes).unwrap();
        let saved = plugin.save_state().unwrap();
        assert!(saved.len() >= bytes.len());
        plugin.load_state(&saved).unwrap();
        plugin.prepare_offline_render().unwrap();
        let mut rendered = noctave_forge::dry_take(3, rate);
        rendered.truncate(10000);
        let (latency, expected) = render_native(p, &files, rate, &rendered);
        assert_eq!(plugin.latency_samples() as usize, latency);
        for (j, x) in rendered.chunks_mut(256).enumerate() {
            plugin
                .process(
                    x,
                    None,
                    120.,
                    (j * 256) as i64,
                    j as f64 * 512. / rate as f64,
                    true,
                )
                .unwrap();
        }
        let delta = expected
            .iter()
            .flatten()
            .zip(rendered.iter().flatten())
            .map(|(a, b)| (a - b).abs())
            .fold(0f32, f32::max);
        println!(
            "Forge {rate} Hz, latency {latency}, peak delta {delta:e}, saved {} bytes",
            saved.len()
        );
        assert!(delta < 0.0001, "native and VST3 differ");
    }
}
