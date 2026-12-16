use super::*;
fn riff(r: f32, len: usize) -> Vec<[f32; 2]> {
    (0..len)
        .map(|i| {
            let t = i as f32 / r;
            let x = (t * 517.).sin() * 0.19 + (t * 1190.).sin() * 0.07;
            [x, x * 0.8]
        })
        .collect()
}
#[test]
fn every_program_has_a_distinct_rig_and_valid_controls() {
    let mut names = std::collections::HashSet::new();
    let mut recipes = std::collections::HashSet::new();
    for (i, b) in factory().iter().enumerate() {
        assert!(names.insert(b.name));
        assert!(b.patch.check());
        assert_eq!(b.patch.ix(0), i);
        let mut p = b.patch;
        p.0[0] = 0.;
        p.0[9] = 0.;
        assert!(recipes.insert(p.0.map(f32::to_bits)));
        for (j, par) in PARAMS.iter().enumerate() {
            if !options(j).is_empty() {
                assert_eq!(par.steps() + 1, options(j).len() as i32);
                assert!(p.ix(j) < options(j).len());
            }
        }
        assert_eq!(
            p,
            serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap()
        );
    }
}
#[test]
fn each_pedal_and_post_processor_changes_the_signal() {
    let mut engine = Engine::new(48000.);
    let mut p = Patch::defaults();
    for i in [57, 58, 59, 60, 66, 69, 73, 77, 79, 56] {
        p.0[i] = 0.;
    }
    p.0[8] = 0.9;
    p.0[65] = 0.;
    p.0[61] = 0.68;
    p.put(70, 52.);
    p.0[72] = 0.75;
    let input = riff(48000., 18240);
    let mut outputs = std::collections::HashSet::new();
    for i in [57, 66, 69, 73, 77, 79] {
        for j in 1..options(i).len() {
            let mut v = p;
            v.put(i, j as f32);
            if i == 66 {
                v.0[68] = 0.49
            }
            engine.set_patch(v);
            engine.reset();
            let mut sig = input.clone();
            engine.process(&mut sig);
            assert!(sig.iter().flatten().all(|s| s.is_finite() && s.abs() < 1.));
            let fp: Vec<_> = sig
                .iter()
                .step_by(32)
                .map(|s| (s[0] * 100000.) as i32)
                .collect();
            assert!(
                outputs.insert(fp),
                "duplicate {} {}",
                PARAMS[i].name,
                options(i)[j]
            );
        }
    }
}
#[test]
fn playback_is_block_invariant_and_bypass_exact() {
    for rate in [44100., 48000., 96000., 192000.] {
        let mut engine = Engine::new(rate);
        let mut p = factory()[400].patch;
        let dry = riff(rate, 8192);
        engine.set_patch(p);
        engine.reset();
        let mut a = dry.clone();
        engine.process(&mut a);
        engine.reset();
        let mut b = dry.clone();
        for block in b.chunks_mut(73) {
            engine.process(block)
        }
        assert_eq!(a, b);
        p.put(14, 1.);
        engine.set_patch(p);
        let mut bypass = dry.clone();
        engine.process(&mut bypass);
        assert_eq!(dry, bypass);
    }
}
#[test]
fn stress_all_controls_at_extremes() {
    for rate in [8000., 44100., 48000., 96000., 384000.] {
        let mut amp = Engine::new(rate);
        for x in [0., 1.] {
            let mut v = Patch([x; N]);
            v.0[14] = 0.;
            v.0[20] = 0.;
            v.0[21] = 0.;
            v.0[91] = 1.;
            amp.set_patch(v);
            amp.reset();
            for _ in 0..4200 {
                assert!(
                    amp.tick([f32::NAN, 0.5])
                        .iter()
                        .all(|s| s.is_finite() && s.abs() <= 1.)
                );
            }
        }
    }
}

pub(crate) fn sample_ir() -> Attachment {
    let mut wav = std::io::Cursor::new(Vec::new());
    let mut w = hound::WavWriter::new(
        &mut wav,
        hound::WavSpec {
            sample_rate: 44100,
            channels: 2,
            bits_per_sample: 24,
            sample_format: hound::SampleFormat::Int,
        },
    )
    .unwrap();
    for n in 0..2000 {
        for ch in 0..2 {
            w.write_sample::<i32>(if n == 1 + ch * 14 {
                4000000
            } else if n == 299 + ch * 19 {
                -800000
            } else {
                0
            })
            .unwrap();
        }
    }
    w.finalize().unwrap();
    Attachment::from_ir(wav.into_inner(), "Twin").unwrap()
}
#[test]
fn old_array_state_preserves_legacy_controls_and_is_neutral() {
    let old = &factory()[340].patch.0[..LEGACY];
    let restored: Patch = serde_json::from_slice(&serde_json::to_vec(old).unwrap()).unwrap();
    assert_eq!(&restored.0[..LEGACY], old);
    for id in [
        DROP, PICK, HOWL, DOUBLE, PALM, CHIME, TOUCH, HOLD, MATCH, IR_A, IR_B, NAM, MIDI, BOOST,
    ] {
        assert_eq!(restored.0[id], 0.)
    }
    assert_eq!(restored.v(VOLUME), 100.);
    assert_eq!(restored.v(TRIM_A), 0.);
    assert!(serde_json::from_slice::<Patch>(&serde_json::to_vec(&old[..98]).unwrap()).is_err());
    for (id, par) in PARAMS.iter().enumerate() {
        assert_eq!(id, par.id);
    }
}
#[test]
fn file_validation_rejects_corrupt_or_unbounded_assets() {
    assert!(Attachment::from_ir(vec![0; 84], "bad").is_err());
    assert!(Attachment::from_ir(vec![0; files::MAX_IR + 1], "big").is_err());
    assert!(neural::parse(br#"{"version":"0.7.0","architecture":"Linear","weights":[],"config":{"receptive_field":100000000}}"#).is_err());
    let mut wav = std::io::Cursor::new(Vec::new());
    let mut w = hound::WavWriter::new(
        &mut wav,
        hound::WavSpec {
            sample_rate: 48000,
            channels: 1,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        },
    )
    .unwrap();
    w.write_sample::<f32>(f32::NAN).unwrap();
    w.finalize().unwrap();
    assert!(Attachment::from_ir(wav.into_inner(), "bad").is_err());
}
#[test]
fn portable_ir_changes_sound_and_restores_both_sides() {
    let mut files = Assets::default();
    files.ir[0] = Some(sample_ir());
    let mut p = factory()[0].patch;
    p.0[17] = 0.;
    p.put(IR_A, 7.);
    let audio = riff(48000., 6000);
    let mut engine = Engine::new(48000.);
    let render = |e: &mut Engine| {
        e.set_patch(p);
        e.reset();
        let mut out = audio.clone();
        e.process(&mut out);
        out
    };
    let factory = render(&mut engine);
    engine.set_assets(&files).unwrap();
    let a = render(&mut engine);
    let loaded: Assets = serde_json::from_slice(&serde_json::to_vec(&files).unwrap()).unwrap();
    assert_eq!(files, loaded);
    let mut fresh = Engine::new(48000.);
    fresh.set_assets(&loaded).unwrap();
    let b = render(&mut fresh);
    assert!(a == b, "Cold reload differs");
    assert!(a != factory, "IR not in signal path");
    assert!(a.iter().flatten().all(|v| v.is_finite() && v.abs() < 1.));
}
fn compare_blocks(p: Patch, files: &Assets, rate: f32, n: usize) {
    let mut e = Engine::new(rate);
    e.set_assets(files).unwrap();
    e.set_patch(p);
    e.reset();
    let mut a = riff(rate, n);
    let mut b = a.clone();
    e.process(&mut a);
    e.reset();
    let mut at = 0;
    for size in [3, 137, 19, 71, 1, 285].into_iter().cycle() {
        let end = (at + size).min(b.len());
        e.process(&mut b[at..end]);
        at = end;
        if at >= b.len() {
            break;
        }
    }
    let delta = a
        .iter()
        .flatten()
        .zip(b.iter().flatten())
        .map(|(&x, &y)| (x - y).abs())
        .fold(0f32, f32::max);
    println!(
        "{rate}, peak delta {delta:e}, latency {}",
        e.latency_frames()
    );
    assert!(a.iter().flatten().any(|x| x.abs() > 0.001));
    assert!(a.iter().flatten().all(|x| x.is_finite() && x.abs() < 1.));
    assert!(
        delta < 1e-4,
        "partition-dependent output at {rate} Hz: {delta}"
    );
}
#[test]
fn neural_captures_and_mixed_rate_render_with_ir_and_uneven_blocks() {
    let mut p = Patch::defaults();
    p.put(NAM, 1.);
    p.put(NAM_CAB, 1.);
    p.put(IR_A, 7.);
    p.put(73, 7.);
    p.put(96, 0.);
    for (j, capture) in [Capture::Clean, Capture::Driven].into_iter().enumerate() {
        let files = Assets {
            ir: [Some(sample_ir()), None],
            capture,
            ..Default::default()
        };
        assert!(files.capture.has_cab());
        for rate in [44100., 48000., 96000., 192000.] {
            p.put(13, j as f32);
            compare_blocks(p, &files, rate, 10213)
        }
    }
}
#[test]
fn dry_auditions_and_neural_silence_are_separate() {
    for id in 0..TAKES.len() {
        let take = dry_take(id, 48000);
        assert!(take.len() > 3 * 48000);
        let peak = take.iter().map(|x| x[0].abs()).fold(0., f32::max);
        assert!((0.1..0.55).contains(&peak));
        assert!(take.iter().all(|x| x[0] == x[1]));
    }
    for rate in [44100., 48000.] {
        for capture in [Capture::Clean, Capture::Driven] {
            let mut e = Engine::new(rate);
            e.set_assets(&Assets {
                capture,
                ..Default::default()
            })
            .unwrap();
            let mut p = Patch::defaults();
            p.put(NAM, 1.);
            e.set_patch(p);
            e.reset();
            let mut block = [[0.; 2]; 73];
            for _ in 0..80 {
                e.process(&mut block);
                assert_eq!(block, [[0.; 2]; 73]);
            }
        }
    }
}
#[test]
fn quick_tone_dials_still_work_with_a_full_neural_rig() {
    let mut e = Engine::new(48000.);
    e.set_assets(&Assets {
        capture: Capture::Clean,
        ..Default::default()
    })
    .unwrap();
    let mut p = Patch::defaults();
    p.put(NAM, 1.);
    p.put(NAM_CAB, 2.);
    p.put(17, 0.);
    let dry = dry_take(0, 48000);
    for id in [4, 5, 6] {
        let [a, b] = [0., 1.].map(|value| {
            let mut take = dry[..12000].to_vec();
            let mut test = p;
            test.0[id] = value;
            e.set_patch(test);
            e.reset();
            e.process(&mut take);
            take
        });
        assert!(
            a.iter().zip(b).any(|(x, y)| (x[0] - y[0]).abs() > 0.001),
            "Quick {id}"
        );
    }
}
#[test]
fn animated_dynamics_stay_continuous_across_blocks() {
    let mut p = factory()[409].patch;
    for (k, v) in [
        (DROP, 5.),
        (HOWL, 65.),
        (MATCH, 75.),
        (EQ, 6.),
        (EQ + 3, -3.),
        (PICK, 5.),
        (HOLD, 28.),
        (73, 7.),
        (96, 0.),
        (DOUBLE, 3.),
        (56, 45.),
    ] {
        p.put(k, v)
    }
    for rate in [44100., 48000., 96000.] {
        compare_blocks(p, &Assets::default(), rate, 18437)
    }
}
#[test]
fn controllers_are_opt_in_channel_filtered_and_recall_scenes() {
    let mut p = Patch::defaults();
    let before = p;
    assert!(!foot_control(&mut p, 0, 28, 127));
    assert_eq!(p, before);
    p.put(MIDI, 1.);
    p.put(CHANNEL, 3.);
    assert!(!foot_control(&mut p, 0, 28, 127));
    assert!(foot_control(&mut p, 2, 28, 127));
    assert_eq!(p.ix(14), 1);
    assert!(foot_control(&mut p, 2, 28, 0));
    assert_eq!(p.ix(14), 0);
    assert!(foot_control(&mut p, 2, 25, 127));
    assert_eq!(p.ix(SKIP + 1), 1);
    assert!(foot_control(&mut p, 2, 21, 127));
    assert_eq!(p.ix(DROP), 12);
    assert!(foot_control(&mut p, 2, 83, 127));
    assert_eq!(p.ix(1), 3);
    assert!(!foot_control(&mut p, 2, 83, 0));
    assert_eq!(p.ix(1), 3);
    assert_eq!(p.ix(DROP), 12);
    assert_eq!(p.ix(MIDI), 1);
    assert_eq!(p.ix(CHANNEL), 3);
}
#[test]
fn meters_are_isolated_and_input_calibration_rejects_silence() {
    let a = monitor(1058);
    let b = monitor(2058);
    let mut e = Engine::new(48000.);
    e.monitor(a.clone());
    let mut di = dry_take(0, 48000);
    let offline = calibrate_di(&di, 48000).unwrap();
    e.process(&mut di);
    let [input, output, _] = monitor(1058).peaks();
    assert!(input > 0.24 && input < 0.26 && output > 0.01);
    assert_eq!(b.peaks(), [0.; 3]);
    assert!(a.chunks() > 400);
    assert!((a.calibrate(0).unwrap().trim - offline.trim).abs() < 0.02);
    assert!(calibrate_di(&vec![[0.; 2]; 48000], 48000).is_err());
    assert!(calibrate_di(&vec![[1.; 2]; 48000], 48000).is_err());
    assert!(a.spectrum().iter().all(|x| x.is_finite()));
}
#[test]
fn match_reduce_spectral_error_on_real_recording() {
    let mut p = Patch::defaults();
    let files = Assets::default();
    let mut dry = dry_take(0, 48000);
    dry.truncate(48000);
    let mut e = Engine::new(48000.);
    e.set_assets(&files).unwrap();
    let measure = |p: Patch, e: &mut Engine| {
        let mut x = dry.clone();
        e.set_patch(p);
        e.reset();
        e.process(&mut x);
        Profile::measure(&x, 48000).unwrap()
    };
    let src = measure(p, &mut e);
    let mut target = p;
    target.put(MATCH, 100.);
    target.put(EQ + 2, 4.);
    target.put(EQ + 6, -5.);
    target.put(EQ + 5, -2.);
    let dst = measure(target, &mut e);
    let diff = |a: &Profile| {
        a.bands
            .iter()
            .zip(dst.bands)
            .map(|(x, y)| (x - y).powi(2))
            .sum::<f32>()
            .sqrt()
    };
    for (i, v) in src.curve(&dst).into_iter().enumerate() {
        p.put(EQ + i, v)
    }
    p.put(MATCH, 75.);
    let changed = measure(p, &mut e);
    println!(
        "Profile distance {:.3} -> {:.3}",
        diff(&src),
        diff(&changed)
    );
    assert!(diff(&changed) < diff(&src) * 0.74);
    assert!(src.curve(&src).iter().all(|v| v.abs() < 1e-6));
}
#[test]
fn every_new_module_changes_the_audible_path() {
    let mut dry = dry_take(2, 48000);
    dry.truncate(26400);
    let mut e = Engine::new(48000.);
    let base = Patch::defaults();
    let mut reference = dry.clone();
    e.process(&mut reference);
    let mut fingerprints = std::collections::HashSet::new();
    for (id, last) in [
        (IR_A, 6),
        (PICK, 6),
        (DOUBLE, 3),
        (DROP, 12),
        (HOWL, 1),
        (PALM, 1),
        (CHIME, 1),
        (TOUCH, 1),
        (BOOST, 1),
    ] {
        for k in 1..=last {
            let mut p = base;
            p.put(id, if PARAMS[id].discrete { k as f32 } else { 85. });
            if id == DOUBLE {
                p.put(56, 62.)
            }
            if id == HOWL {
                p.put(BLOOM, 160.)
            }
            e.set_patch(p);
            e.reset();
            let mut x = dry.clone();
            e.process(&mut x);
            let rms = (x
                .iter()
                .zip(&reference)
                .map(|(a, b)| (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2))
                .sum::<f32>()
                / (2 * x.len()) as f32)
                .sqrt();
            assert!(rms > 0.0001, "No audible change for {id}={k}, {rms}");
            assert!(
                fingerprints.insert(
                    x.iter()
                        .step_by(20)
                        .map(|s| (s[1] * 10000.) as i32)
                        .collect::<Vec<_>>()
                ),
                "Duplicate {id}={k}"
            );
        }
    }
}
