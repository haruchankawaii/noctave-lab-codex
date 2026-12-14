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
