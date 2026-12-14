use noctave_lab::{
    dsp::EffectChain,
    effects::{AudioEffect, EffectKind, EffectSettings},
};
#[test]
fn guitar_rig_is_editable_serializable_and_bypassable() {
    let mut e = AudioEffect::new(EffectKind::Forge);
    let EffectSettings::Forge { patch } = &mut e.settings else {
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
            let delta = compare.iter().flatten().zip(frames.iter().flatten())
                .map(|(a, b)| (a - b).abs()).fold(0f32, f32::max);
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
