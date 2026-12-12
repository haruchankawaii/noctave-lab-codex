use crate::{
    bank::Bank,
    engine::Pulse,
    patch::{ELECTRONIC, LIVE_KITS, P, PARAMS, PRESETS, Patch},
    vst,
};
use std::{collections::HashSet, path::Path};

fn engine() -> Pulse {
    let path = std::env::var("NOCTAVE_PULSE_TEST_BANK").expect("Use scripts/build-pulse.ps1");
    Pulse::new(Bank::shared(Path::new(&path)).unwrap(), 48000.)
}
fn peak(e: &mut Pulse, n: usize) -> f32 {
    (0..n)
        .flat_map(|_| e.sample())
        .map(|s| {
            assert!(s.is_finite() && s.abs() <= 0.981);
            s.abs()
        })
        .fold(0., f32::max)
}
#[test]
fn presets_roundtrip_without_audition() {
    let mut sets = HashSet::new();
    for (i, kit) in PRESETS.iter().enumerate() {
        assert!(sets.insert(kit.name));
        let mut p = Patch::from_program(i);
        p.apply(P::Hit as usize, 1.);
        let q = vst::decode(&vst::encode(p)).unwrap();
        assert_eq!(q, Patch::from_program(i));
    }
    assert_eq!(sets.len(), 108);
}
#[test]
#[ignore]
fn every_kit_and_pad_sounds_and_resets() {
    let mut e = engine();
    for i in 0..PRESETS.len() {
        e.load_patch(Patch::from_program(i));
        for j in 1..=16 {
            e.reset();
            e.parameter(
                P::Hit as usize,
                PARAMS[P::Hit as usize].normalized(j as f32),
            );
            assert!(peak(&mut e, 4096) > 0.02, "kit {i} pad {j}");
        }
    }
    e.reset();
    assert_eq!(peak(&mut e, 8192), 0.);
}
#[test]
#[ignore]
fn velocity_choke_and_sub_release() {
    let mut e = engine();
    e.parameter(P::Room as usize, 0.);
    e.note_on(36, 0, 1, 0.25, 0.);
    let soft = peak(&mut e, 3000);
    e.reset();
    e.note_on(36, 0, 2, 1., 0.);
    assert!(peak(&mut e, 3000) > soft * 2.);
    e.reset();
    e.note_on(46, 0, 1, 1., 0.);
    assert!(peak(&mut e, 2400) > 0.05);
    e.note_on(42, 0, 2, 1., 0.);
    peak(&mut e, 192000);
    assert!(peak(&mut e, 1000) < 0.0001);
    for key in 24..=35 {
        e.note_on(key, 0, 1, 1., 0.);
        assert!(peak(&mut e, 4000) > 0.1);
        e.note_off(key, 0, 1);
        peak(&mut e, 11000);
        assert!(peak(&mut e, 2000) < 0.0001);
    }
}
#[test]
#[ignore]
fn dense_rolls_at_multiple_rates() {
    let mut e = engine();
    for hz in [44100., 48000., 96000.] {
        e.prepare(hz).unwrap();
        for i in 0..80 {
            for key in 36..=51 {
                e.note_on(key, 0, i, 1., 0.)
            }
            assert!(peak(&mut e, 512) > 0.01);
        }
    }
}
#[test]
#[ignore]
fn render_sampler() {
    use std::io::Write;
    let Ok(path) = std::env::var("PULSE_PREVIEW") else {
        return;
    };
    let mut file = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
    let mut e = engine();
    // Identical two-bar performance for direct, level-stable comparisons.
    for kit in 0..ELECTRONIC {
        let (bpm, kick, snare, extra) = (120, 0x4941u16, 0x1010u16, 50);
        e.load_patch(Patch::from_program(kit));
        for step in 0..32 {
            let bit = 1 << (step % 16);
            if kick & bit != 0 {
                e.note_on(36, 0, -1, 1., 0.);
            }
            if snare & bit != 0 {
                e.note_on(38, 0, -1, 0.95, 0.);
                e.note_on(39, 0, -1, 0.55, 0.);
            }
            if step % 2 == 0 {
                e.note_on(
                    if step % 8 == 6 { 46 } else { 42 },
                    0,
                    -1,
                    if step % 4 == 0 { 0.6 } else { 0.84 },
                    0.,
                );
            }
            if step == 18 {
                e.note_on(extra, 0, -1, 0.67, 0.);
            }
            if step == 23 {
                e.note_on(48, 0, -1, 0.82, 0.);
            }
            if step == 16 || step == 24 {
                e.note_on(if step % 16 == 0 { 29 } else { 32 }, 0, -1, 0.61, 0.);
            }
            if step % 8 == 5 {
                for key in [29, 32] {
                    e.note_off(key, 0, -1);
                }
            }
            let len = 720000 / bpm;
            for i in 0..len {
                let fade = if step == 31 {
                    ((len - i) as f32 / 1800.).min(1.)
                } else {
                    1.
                };
                for x in e.sample() {
                    file.write_all(&(fade * x).to_le_bytes()).unwrap();
                }
            }
        }
    }
}

#[test]
fn old_session_selects_legacy_kit() {
    for index in 0..60 {
        let mut bytes = vst::encode(Patch::from_program(index + ELECTRONIC + LIVE_KITS));
        bytes[..8].copy_from_slice(b"NCPULS01");
        bytes[8..12].copy_from_slice(&(index as f32 / 59.).to_le_bytes());
        assert_eq!(
            vst::decode(&bytes),
            Some(Patch::from_program(index + ELECTRONIC + LIVE_KITS))
        );
    }
}

#[test]
#[ignore]
fn every_recorded_pad_changes_with_program_at_flat_settings() {
    let mut e = engine();
    for key in 36..=51 {
        let mut renders = HashSet::new();
        for i in 0..ELECTRONIC + LIVE_KITS {
            e.reset();
            e.parameter(P::Program as usize, PARAMS[0].normalized(i as f32));
            e.parameter(
                P::Output as usize,
                PARAMS[P::Output as usize].normalized(-5.),
            );
            e.note_on(key, 0, 0, 0.9, 0.);
            let audio: Vec<_> = (0..4800)
                .map(|_| (e.sample()[0] * 4096.).round() as i16)
                .collect();
            assert!(
                renders.insert(audio),
                "same sound on MIDI {key} program {i}"
            );
        }
    }
}

#[test]
fn restore_all_v11_programs() {
    for index in 0..72 {
        let patch = Patch::from_program(index + ELECTRONIC);
        let mut bytes = vst::encode(patch);
        bytes[..8].copy_from_slice(b"NCPULS02");
        bytes[8..12].copy_from_slice(&(index as f32 / 71.).to_le_bytes());
        assert_eq!(vst::decode(&bytes), Some(patch));
    }
}
#[test]
#[ignore]
fn electronic_hits_are_distinct_after_decoding() {
    let mut e = engine();
    let mut unique = HashSet::new();
    for i in 0..ELECTRONIC {
        e.load_patch(Patch::from_program(i));
        for key in (36..=51).filter(|&key| key != 48) {
            e.reset();
            e.note_on(key, 0, -1, 1., 0.);
            let samples: Vec<_> = (0..6000).map(|_| e.sample()[0]).collect();
            let max = samples.iter().copied().map(f32::abs).fold(0., f32::max);
            assert!(max > 0.005);
            assert!(
                unique.insert(
                    samples
                        .iter()
                        .map(|x| (x / max * 1000.).round() as i16)
                        .collect::<Vec<_>>()
                ),
                "kit {i}, pad {key}"
            );
        }
    }
    assert_eq!(unique.len(), 540);
}
