use crate::bank::Bank;
use std::{
    path::PathBuf,
    sync::{Arc, OnceLock},
};

use super::{
    engine::Strings,
    patch::{P, PARAMS, PRESETS, Patch},
};

const RATE: usize = 48_000;

fn engine(name: &str) -> Strings {
    static BANK: OnceLock<Arc<Bank>> = OnceLock::new();
    let bank = BANK.get_or_init(|| {
        let path = PathBuf::from(std::env::var_os("NOCTAVE_STRINGS_TEST_BANK").unwrap());
        crate::bank::open_family(&path).unwrap()
    });
    let mut instrument = Strings::new(Arc::clone(bank), RATE as f32);
    let program = PRESETS
        .iter()
        .position(|preset| preset.name == name)
        .unwrap();
    instrument.load_patch(Patch::from_program(program));
    instrument
}

fn set(instrument: &mut Strings, param: P, plain: f32) {
    instrument.parameter(param as usize, PARAMS[param as usize].normalized(plain));
}

fn capture(instrument: &mut Strings, seconds: f32) -> Vec<f32> {
    (0..(seconds * RATE as f32) as usize)
        .map(|_| {
            let [left, right] = instrument.sample();
            assert!(
                left.is_finite() && right.is_finite() && left.abs() <= 0.99 && right.abs() <= 0.99
            );
            (left + right) * 0.5
        })
        .collect()
}

fn rms(data: &[f32]) -> f32 {
    (data.iter().map(|value| value * value).sum::<f32>() / data.len() as f32).sqrt()
}

fn tone(data: &[f32], midi: i16) -> f32 {
    let frequency = 440. * 2_f32.powf(f32::from(midi - 69) / 12.);
    let radians = std::f32::consts::TAU * frequency / RATE as f32;
    let (a, b) = data
        .iter()
        .enumerate()
        .fold((0., 0.), |(a, b), (index, sample)| {
            let window = (std::f32::consts::PI * index as f32 / data.len() as f32)
                .sin()
                .powi(2);
            let (sin, cos) = (index as f32 * radians).sin_cos();
            (a + sin * sample * window, b + cos * sample * window)
        });
    a * a + b * b
}

#[test]
fn preset_names_and_settings_are_distinct() {
    assert_eq!(PRESETS.len(), 80);
    for (index, preset) in PRESETS.iter().enumerate() {
        for (other, prior) in PRESETS[..index].iter().enumerate() {
            assert_ne!(prior.name, preset.name);
            assert_ne!(
                Patch::from_program(other).0[1..],
                Patch::from_program(index).0[1..]
            );
        }
    }
}

#[test]
#[ignore = "requires the CC0 sample bank"]
fn every_factory_preset_is_audible_and_finite() {
    for preset in PRESETS {
        let mut instrument = engine(preset.name);
        assert_eq!(instrument.sample(), [0., 0.]);
        instrument.note_on(60, 0, 1, 0.91, 0.);
        let body = capture(&mut instrument, 1.75);
        assert!(rms(&body) > 0.0025, "Silent preset {}", preset.name);
    }
}

#[test]
#[ignore = "requires the CC0 sample bank"]
fn dynamics_continues_through_the_loop_without_a_new_note() {
    let mut instrument = engine("Solo Cello Natural");
    set(&mut instrument, P::Room, 0.);
    set(&mut instrument, P::Dynamics, 11.);
    instrument.note_on(48, 0, 1, 0.76, 0.);
    capture(&mut instrument, 2.3);
    let soft = capture(&mut instrument, 0.65);
    set(&mut instrument, P::Wheel, 100.);
    capture(&mut instrument, 0.22);
    let strong = capture(&mut instrument, 0.85);
    assert!(tone(&soft, 48) > tone(&soft, 47));
    assert!(rms(&soft) > 0.007);
    assert!(rms(&strong) > rms(&soft) * 1.34);
    instrument.note_off(48, 0, 1);
    capture(&mut instrument, 1.3);
    assert!(rms(&capture(&mut instrument, 0.2)) < 1e-5);
}

#[test]
#[ignore = "requires the CC0 sample bank"]
fn legato_returns_to_the_older_held_key() {
    let mut instrument = engine("Intimate Cello");
    set(&mut instrument, P::Room, 0.);
    set(&mut instrument, P::Release, 160.);
    instrument.note_on(48, 0, 10, 0.84, 0.);
    let first = capture(&mut instrument, 0.75);
    assert!(tone(&first, 48) > tone(&first, 50) * 2.);
    instrument.note_on(50, 0, 11, 0.81, 0.);
    capture(&mut instrument, 0.25);
    let second = capture(&mut instrument, 0.44);
    assert!(tone(&second, 50) > tone(&second, 48) * 2.);
    instrument.note_off(50, 0, 11);
    capture(&mut instrument, 0.21);
    let back = capture(&mut instrument, 0.45);
    assert!(tone(&back, 48) > tone(&back, 50) * 2.);
    instrument.note_off(48, 0, 10);
    capture(&mut instrument, 0.4);
    assert!(rms(&capture(&mut instrument, 0.18)) < 1e-5);
}

#[test]
#[ignore = "requires the CC0 sample bank"]
fn pizzicato_keyswitch_triggers_the_recorded_short_note() {
    let mut instrument = engine("Violin Section");
    set(&mut instrument, P::Room, 0.);
    instrument.note_on(14, 0, 2, 0.8, 0.);
    assert_eq!(instrument.sample(), [0., 0.]);
    instrument.note_off(14, 0, 2);
    instrument.note_on(67, 0, 3, 0.91, 0.);
    let strike = capture(&mut instrument, 0.42);
    assert!(rms(&strike) > 0.008);
    capture(&mut instrument, 1.3);
    assert!(rms(&capture(&mut instrument, 0.2)) < 1e-5);
}

#[test]
#[ignore = "requires the CC0 sample bank"]
fn sustain_pedal_and_release_are_independent() {
    let mut instrument = engine("Violin Section");
    set(&mut instrument, P::Room, 0.);
    set(&mut instrument, P::Pedal, 100.);
    set(&mut instrument, P::Release, 125.);
    instrument.note_on(69, 0, 2, 0.85, 0.);
    capture(&mut instrument, 0.6);
    instrument.note_off(69, 0, 2);
    capture(&mut instrument, 4.);
    assert!(rms(&capture(&mut instrument, 0.4)) > 0.006);
    set(&mut instrument, P::Pedal, 0.);
    capture(&mut instrument, 0.4);
    assert!(rms(&capture(&mut instrument, 0.18)) < 1e-5);
}

#[test]
#[ignore = "requires the CC0 sample bank"]
fn a_released_dense_chord_leaves_no_stranded_voice() {
    let mut instrument = engine("Studio Strings");
    set(&mut instrument, P::Room, 0.);
    set(&mut instrument, P::Release, 50.);
    for pitch in 24..=102 {
        instrument.note_on(pitch, 0, i32::from(pitch), 0.78, 0.);
        instrument.sample();
    }
    assert!(rms(&capture(&mut instrument, 0.6)) > 0.006);
    for pitch in 24..=102 {
        instrument.note_off(pitch, 0, i32::from(pitch));
    }
    capture(&mut instrument, 0.4);
    assert!(rms(&capture(&mut instrument, 0.2)) < 1e-5);
}
