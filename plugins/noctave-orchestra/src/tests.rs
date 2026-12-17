use crate::{
    bank::Library,
    contract::{LEGACY, PREVIEW, PROGRAMS},
    engine::Engine,
    patch::{EDITABLE_END, P, PRESETS, Patch},
    percussion,
    scenes::{Desk, SCORES},
    state, strings, voices, winds,
};
use std::{collections::BTreeSet, path::PathBuf, sync::Arc};

fn resources() -> PathBuf {
    std::env::var_os("NOCTAVE_ORCHESTRA_TEST_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/orchestra/resources")
        })
}
pub(super) fn library() -> Arc<Library> {
    Library::shared(&resources().join("Gallery.pcm")).unwrap()
}

#[test]
fn contract_has_unique_names_and_all_states_round_trip() {
    let mut names = BTreeSet::new();
    for (i, preset) in PRESETS.iter().enumerate() {
        assert_eq!(crate::contract::family(i), format!("{:?}", preset.family));
        assert!(names.insert(preset.name), "{}", preset.name);
        assert!(!preset.category.is_empty());
        let p = Patch::from_program(i);
        assert_eq!(p.program(), i);
        assert!(p.0.iter().all(|v| (0.0..=1.0).contains(v)));
        let encoded = state::encode(p);
        assert_eq!(state::decode(&encoded), Some(p));
    }
    assert_eq!(names.len(), PROGRAMS);
    for (cc, p) in [
        (1, P::Wheel),
        (11, P::Expression),
        (64, P::Pedal),
        (129, P::Bend),
    ] {
        assert_eq!(crate::profile::controller_parameter(cc), Some(p));
    }
    for scene in SCORES {
        let mut desks = BTreeSet::new();
        for part in scene.parts {
            assert!(desks.insert(part.desk as u8));
            let count = match part.desk {
                Desk::Strings => LEGACY[0].count,
                Desk::Winds | Desk::Brass => LEGACY[1].count,
                Desk::Voices => LEGACY[2].count,
                Desk::Percussion => LEGACY[3].count,
                Desk::Gallery => crate::gallery::PROGRAMS.len(),
            };
            assert!(part.program < count);
        }
    }
}

#[test]
fn previous_state_preserves_every_normalized_control_and_program() {
    for (i, desc) in LEGACY.iter().enumerate() {
        for n in 0..desc.count {
            let original = match i {
                0 => strings::patch::Patch::from_program(n).0.to_vec(),
                1 => winds::patch::Patch::from_program(n).0.to_vec(),
                2 => voices::patch::Patch::from_program(n).0.to_vec(),
                _ => percussion::patch::Patch::from_program(n).0.to_vec(),
            };
            let default = Patch::from_program(desc.first + n);
            assert_eq!(default.program(), desc.first + n);
            let mut bytes = desc.magic.to_vec();
            for (j, &value) in original[..desc.saved].iter().enumerate() {
                if j != 0 {
                    assert_eq!(default.unit(desc.ids[j]), value);
                }
                let edited = if j == 0 {
                    value
                } else {
                    (j as f32 * 0.21573).fract()
                };
                bytes.extend(edited.to_le_bytes());
            }
            let migrated = state::decode(&bytes).unwrap();
            assert_eq!(migrated.program(), desc.first + n);
            for j in 1..desc.saved {
                assert_eq!(migrated.unit(desc.ids[j]), (j as f32 * 0.21573).fract())
            }
            assert_eq!(state::decode(&state::encode(migrated)), Some(migrated));
            assert!(state::decode(&bytes[..bytes.len() - 1]).is_none());
            bytes[12..16].copy_from_slice(&f32::NAN.to_le_bytes());
            assert!(state::decode(&bytes).is_none());
        }
    }
    let mut p = Patch::from_program(16);
    p.apply(P::Pedal as usize, 1.);
    p.apply(P::Bend as usize, 0.);
    assert!(p.0[EDITABLE_END..] != state::decode(&state::encode(p)).unwrap().0[EDITABLE_END..]);
    assert!(state::decode(&[0; 9]).is_none());
}

fn measure(e: &mut Engine, frames: usize) -> (f32, f64) {
    let mut peak = 0f32;
    let mut sum = 0f64;
    for _ in 0..frames {
        for x in e.sample() {
            assert!(x.is_finite() && x.abs() <= 1., "Invalid output: {x}");
            peak = peak.max(x.abs());
            sum += f64::from(x * x);
        }
    }
    (peak, (sum / (frames * 2) as f64).sqrt())
}

#[test]
#[ignore = "requires prepared recordings"]
fn audition_every_factory_program() {
    let banks = library();
    assert!(Arc::ptr_eq(&banks, &library()));
    let mut e = Engine::new(banks, 48000.);
    let mut silent = vec![];
    let mut summary = String::from("index,name,key,peak,rms,tail\n");
    for (n, &k) in PREVIEW.iter().enumerate() {
        e.parameter(P::Program as usize, n as f32 / (PROGRAMS - 1) as f32);
        let key = i16::from(k);
        e.note_on(key, 0, 3, 0.78, 0.);
        let (peak, rms) = measure(&mut e, 43200);
        e.note_off(key, 0, 3);
        let (_, tail) = measure(&mut e, 28800);
        let name = PRESETS[n].name;
        summary.push_str(&format!("{n},{name},{key},{peak:.6},{rms:.6},{tail:.6}\n"));
        if peak < 0.001 || rms < 0.00005 {
            silent.push((n, name, key));
        }
    }
    if let Some(report) = std::env::var_os("NOCTAVE_ORCHESTRA_METRICS") {
        std::fs::write(report, summary).unwrap();
    }
    assert!(silent.is_empty(), "{silent:?}");
}

#[test]
#[ignore = "requires prepared recordings"]
fn sustain_expression_and_sample_rate_changes() {
    let mut e = Engine::new(library(), 48000.);
    for rate in [44100, 48000, 96000] {
        for index in [0, 32, 112, 219, 300, 408, 418, 421, 422] {
            e.load_patch(Patch::from_program(index));
            e.prepare(rate as f32).unwrap();
            assert_eq!(e.patch.program(), index);
            let key = i16::from(PREVIEW[index]);
            e.note_on(key, 0, 4, 0.82, 0.);
            assert!(measure(&mut e, rate / 2).0 > 0.001);
            e.note_off(key, 0, 4);
            e.reset();
            assert_eq!(measure(&mut e, 512).0, 0.);
        }
    }
    for index in [418, 421] {
        e.load_patch(Patch::from_program(index));
        e.parameter(P::Pedal as usize, 1.);
        e.note_on(48, 0, 5, 0.8, 0.);
        measure(&mut e, 24000);
        e.note_off(48, 0, 5);
        measure(&mut e, 8 * 96000);
        assert!(measure(&mut e, 9600).0 > 0.001);
        e.parameter(P::Expression as usize, 0.);
        measure(&mut e, 24000);
        assert!(measure(&mut e, 9600).0 < 0.00001);
        e.parameter(P::Expression as usize, 1.);
        e.parameter(P::Pedal as usize, 0.);
        measure(&mut e, 6 * 96000);
        assert!(measure(&mut e, 9600).0 < 0.0001);
    }
}
