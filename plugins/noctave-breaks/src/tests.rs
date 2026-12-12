use crate::{
    bank::Bank,
    engine::Breaks,
    patch::{P, PRESETS, Patch},
    vst,
};
use std::{collections::HashSet, path::Path};

fn engine(rate: f32) -> Breaks {
    Breaks::new(
        Bank::shared(Path::new(
            &std::env::var("NOCTAVE_BREAKS_TEST_BANK").unwrap(),
        ))
        .unwrap(),
        rate,
    )
}
#[test]
fn state_and_mapping() {
    let mut names = HashSet::new();
    for (i, row) in PRESETS.iter().enumerate() {
        let mut patch = Patch::from_program(i);
        assert!(names.insert(row.name));
        assert_eq!(row.pads.into_iter().collect::<HashSet<_>>().len(), 16);
        assert!(row.pads.iter().all(|&p| p < 16 * row.bars));
        patch.apply(P::Swing as usize, 0.41);
        patch.apply(P::Repeat as usize, 0.5);
        assert_eq!(vst::decode(&vst::encode(patch)), Some(patch));
    }
}
#[test]
#[ignore]
fn every_loop_and_slice() {
    let mut e = engine(44100.);
    let mut fingerprints = HashSet::new();
    for (i, row) in PRESETS.iter().enumerate() {
        e.load_patch(Patch::from_program(i));
        e.note_on(60, 0, 1, 1., 0.);
        let mut hash = Vec::new();
        for j in 0..(44100. * 240. * row.bars as f64 / row.bpm).round() as usize {
            let [a, b] = e.sample();
            assert!(a.abs() < 1. && b.abs() < 1.);
            if j % 100 == 0 {
                hash.push((a * 32000.) as i16);
            }
        }
        assert!(fingerprints.insert(hash), "{}", row.name);
        for key in 36..52 {
            e.reset();
            e.note_on(key, 0, 1, 1., 0.);
            let mut peak = 0f32;
            for _ in 0..(44100. * 15. / row.bpm).ceil() as usize {
                let [a, b] = e.sample();
                peak = peak.max(a.abs()).max(b.abs());
            }
            assert!(peak > 0.001, "{} key {key} peak {peak}", row.name);
        }
    }
}
#[test]
#[ignore]
fn sync_and_release() {
    for rate in [44100., 48000., 96000.] {
        let mut e = engine(rate);
        e.host_tempo(Some(120.));
        e.note_on(60, 0, 1, 1., 0.);
        let a: Vec<_> = (0..rate as usize * 4).map(|_| e.sample()).collect();
        for v in &a[..1024] {
            assert!((v[0] - e.sample()[0]).abs() < 1e-4);
        }
        e.note_off(60, 0, 1);
        for _ in 0..5000 {
            e.sample();
        }
        assert_eq!(e.sample(), [0., 0.]);
        e.parameter(P::Hit as usize, 1.);
        assert!((0..8192).any(|_| e.sample()[0].abs() > 0.01));
        e.parameter(P::Hit as usize, 0.);
        for _ in 0..5000 {
            e.sample();
        }
        assert_eq!(e.sample(), [0., 0.]);
    }
}
#[test]
#[ignore]
fn remix_modes() {
    let mut e = engine(48000.);
    let mut hashes = HashSet::new();
    for key in 60..=65 {
        e.reset();
        e.note_on(key, 1, 10, 0.88, 0.);
        let mut hash = Vec::new();
        for j in 0..96000 {
            if j == 30000 {
                e.host_tempo(Some(160.));
            }
            let sample = e.sample();
            assert!(sample.iter().all(|x| x.abs() < 1.));
            if j % 60 == 0 {
                hash.push((sample[0] * 20000.) as i16);
            }
        }
        e.host_tempo(None);
        assert!(hashes.insert(hash));
    }
}

#[test]
#[ignore]
fn accelerated_audio_and_reverse_pads() {
    let mut e = engine(44100.);
    e.host_tempo(Some(210.));
    e.parameter(P::Speed as usize, 1.);
    e.parameter(P::Swing as usize, 0.6);
    e.note_on(60, 0, 1, 1., 0.);
    e.note_on(72, 0, 2, 1., 0.);
    let mut power = 0.;
    for _ in 0..48000 {
        let [a, b] = e.sample();
        assert!(a.abs() < 1. && b.abs() < 1.);
        power += a * a + b * b;
    }
    assert!(power > 1.);
}
