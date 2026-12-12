use crate::{
    bank::Bank,
    engine::Atmos,
    patch::{P, PRESETS, Patch, SOUNDS},
    vst,
};
use std::{collections::HashSet, io::Write, path::Path};
fn instrument(rate: f32) -> Atmos {
    Atmos::new(
        Bank::shared(Path::new(
            &std::env::var("NOCTAVE_ATMOS_TEST_BANK").unwrap(),
        ))
        .unwrap(),
        rate,
    )
}
#[test]
fn programs() {
    let mut pairs = HashSet::new();
    let mut labels = HashSet::new();
    let mut coverage = HashSet::new();
    for (i, p) in PRESETS.iter().enumerate() {
        assert!(labels.insert(p.name));
        let patch = Patch::from_program(i);
        assert_eq!(Some(patch), vst::decode(&vst::encode(patch)));
        let mut ids = [P::A, P::B, P::C, P::D].map(|q| patch.plain(q) as usize);
        coverage.extend(ids);
        ids[..2].sort();
        assert!(pairs.insert([ids[0], ids[1]]));
        ids.sort();
        assert!(ids.windows(2).all(|p| p[0] != p[1]));
    }
    assert_eq!(coverage.len(), SOUNDS.len() - 1);
}
#[test]
#[ignore]
fn render_bank() {
    let mut e = instrument(24000.);
    let mut out = std::env::var("ATMOS_RENDER")
        .ok()
        .map(|p| std::io::BufWriter::new(std::fs::File::create(p).unwrap()));
    let mut hashes = HashSet::new();
    for (i, p) in PRESETS.iter().enumerate() {
        e.load_patch(Patch::from_program(i));
        let mut power = 0.;
        let mut fingerprint = Vec::new();
        for j in 0..72000 {
            if j == 0 || j == 18000 || j == 24000 {
                e.note_on(
                    if j == 0 {
                        60
                    } else if j == 18000 {
                        55
                    } else {
                        72
                    },
                    0,
                    j,
                    0.85,
                    0.,
                )
            }
            if j == 54000 {
                for n in [60, 55, 72] {
                    e.note_off(n, 0, -1)
                }
            }
            let [a, b] = e.sample();
            assert!(a.abs() < 1. && b.abs() < 1.);
            power += a * a + b * b;
            if j % 300 == 0 {
                fingerprint.push((a * 25000.) as i16)
            }
            if let Some(f) = out.as_mut() {
                f.write_all(&((a + b) * 0.5).to_le_bytes()).unwrap();
            }
        }
        assert!(power > 0.1, "{}", p.name);
        assert!(hashes.insert(fingerprint));
    }
}
#[test]
#[ignore]
fn corners_and_rates() {
    for rate in [44100., 48000., 96000.] {
        let mut e = instrument(rate);
        for i in 0..4 {
            let mut p = Patch::from_program(0);
            p.apply(P::X as usize, (i % 2) as f32);
            p.apply(P::Y as usize, (i / 2) as f32);
            p.apply(P::Pedal as usize, 1.);
            e.load_patch(p);
            e.note_on(60, 0, 1, 1., 0.);
            e.note_off(60, 0, 1);
            let sum: f32 = (0..rate as usize).map(|_| e.sample()[0].abs()).sum();
            assert!(sum > 1.);
            e.parameter(P::Pedal as usize, 0.);
        }
        for k in 0..64 {
            e.note_on(32 + k, 0, 1, 0.9, 0.);
        }
        for _ in 0..5000 {
            assert!(e.sample().iter().all(|x| x.abs() < 1.));
        }
    }
}

#[test]
#[ignore]
fn ambience_keeps_its_speed_even_in_reverse_mode() {
    let mut e = instrument(48000.);
    let mut p = Patch::from_program(0);
    p.apply(
        P::B as usize,
        crate::patch::PARAMS[P::B as usize].normalized(65.),
    );
    p.apply(P::Mode as usize, 2. / 3.);
    p.apply(P::X as usize, 1.);
    p.apply(P::Y as usize, 0.);
    p.apply(P::Bloom as usize, 0.);
    p.apply(P::Attack as usize, 0.);
    let mut play = |key, bend| {
        p.apply(P::Bend as usize, bend);
        e.load_patch(p);
        e.note_on(key, 0, 1, 1., 0.);
        (0..24000).map(|_| e.sample()).collect::<Vec<_>>()
    };
    let first = play(48, 0.);
    assert!(first.iter().any(|s| s[0].abs() > 0.001));
    assert_eq!(first, play(72, 1.));
}
