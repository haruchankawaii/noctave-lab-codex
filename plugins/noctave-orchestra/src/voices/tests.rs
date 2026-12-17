use crate::bank::{Bank, Mapping};
use std::{
    path::PathBuf,
    sync::{Arc, OnceLock},
};

use super::{
    engine::Voices,
    patch::{Group, P, PARAMS, PRESETS, Patch, Vowel},
};

const RATE: usize = 48_000;

fn bank() -> Arc<Bank> {
    static BANK: OnceLock<Arc<Bank>> = OnceLock::new();
    Arc::clone(BANK.get_or_init(|| {
        let path = PathBuf::from(std::env::var_os("NOCTAVE_VOICES_TEST_BANK").unwrap());
        crate::bank::open_family(&path).unwrap()
    }))
}

fn engine(name: &str) -> Voices {
    let mut instrument = Voices::new(bank(), RATE as f32);
    let index = PRESETS
        .iter()
        .position(|preset| preset.name == name)
        .unwrap();
    instrument.load_patch(Patch::from_program(index));
    instrument
}

fn parameter(instrument: &mut Voices, param: P, plain: f32) {
    instrument.parameter(param as usize, PARAMS[param as usize].normalized(plain));
}

fn render(instrument: &mut Voices, seconds: f32) -> Vec<f32> {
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

fn rms(samples: &[f32]) -> f32 {
    (samples.iter().map(|value| value * value).sum::<f32>() / samples.len() as f32).sqrt()
}

fn tone(samples: &[f32], midi: i16) -> f32 {
    let hz = 440. * 2_f32.powf(f32::from(midi - 69) / 12.);
    let radians = std::f32::consts::TAU * hz / RATE as f32;
    let (a, b) = samples
        .iter()
        .enumerate()
        .fold((0., 0.), |(a, b), (index, value)| {
            let t = index as f32;
            let weight = (std::f32::consts::PI * t / samples.len() as f32)
                .sin()
                .powi(2);
            let (sin, cos) = (t * radians).sin_cos();
            (a + value * weight * sin, b + value * weight * cos)
        });
    a * a + b * b
}

#[test]
fn all_factory_presets_have_unique_names_and_settings() {
    assert_eq!(PRESETS.len(), 80);
    for (current, preset) in PRESETS.iter().enumerate() {
        for (earlier, other) in PRESETS[..current].iter().enumerate() {
            assert_ne!(preset.name, other.name);
            assert_ne!(
                Patch::from_program(current).0[1..],
                Patch::from_program(earlier).0[1..]
            );
        }
    }
}

#[test]
#[ignore = "requires the licensed sample bank"]
fn every_preset_produces_audible_finite_output() {
    for preset in PRESETS {
        let mut instrument = engine(preset.name);
        assert_eq!(instrument.sample(), [0., 0.]);
        instrument.note_on(60, 0, 1, 0.87, 0.);
        assert!(
            rms(&render(&mut instrument, 1.65)) > 0.0021,
            "Silent preset {}",
            preset.name
        );
    }
}

#[test]
#[ignore = "requires the licensed sample bank"]
fn mod_wheel_changes_the_vowel_on_a_held_pitch() {
    let mut reference = engine("Studio Choir");
    let mut morph = engine("Studio Choir");
    for instrument in [&mut reference, &mut morph] {
        parameter(instrument, P::Room, 0.);
        parameter(instrument, P::Morph, 0.);
        instrument.reset();
        instrument.note_on(60, 0, 1, 0.83, 0.);
    }
    let straight = render(&mut reference, 0.68);
    assert_eq!(straight, render(&mut morph, 0.68));
    parameter(&mut morph, P::Wheel, 100.);
    let new_vowel = render(&mut morph, 0.92);
    let same_vowel = render(&mut reference, 0.92);
    let changed: Vec<_> = new_vowel
        .iter()
        .zip(&same_vowel)
        .map(|(a, b)| a - b)
        .collect();
    assert!(rms(&changed[RATE / 6..]) > rms(&same_vowel[RATE / 6..]) * 0.54);
    assert!(tone(&new_vowel[RATE / 6..], 60) > tone(&new_vowel[RATE / 6..], 58) * 3.);
}

#[test]
#[ignore = "requires the licensed sample bank"]
fn bass_ah_uses_recorded_intervals_in_both_directions() {
    let bank = bank();
    for (from, to) in [(45, 47), (47, 45)] {
        let source = Group::Deep.transition(Vowel::Ah, from, to).unwrap();
        let sample = bank
            .select(source, to as u8, 80, 0, Mapping::Natural)
            .unwrap();
        assert_eq!(sample.root, to as u8);
        assert!(sample.frames > 14_000 && sample.loop_start > 2048);
    }
    let mut instrument = engine("Deep Ah Legato");
    parameter(&mut instrument, P::Room, 0.);
    instrument.note_on(45, 0, 1, 0.87, 0.);
    render(&mut instrument, 0.52);
    instrument.note_on(47, 0, 2, 0.83, 0.);
    render(&mut instrument, 0.29);
    let raised = render(&mut instrument, 0.58);
    assert!(tone(&raised, 47) > tone(&raised, 45) * 2.);
    instrument.note_off(47, 0, 2);
    render(&mut instrument, 0.28);
    let lower = render(&mut instrument, 0.61);
    assert!(tone(&lower, 45) > tone(&lower, 47) * 2.);
}

#[test]
#[ignore = "requires the licensed sample bank"]
fn pedal_lift_releases_the_sustained_voices() {
    let mut instrument = engine("High Choir Oh");
    parameter(&mut instrument, P::Room, 0.);
    parameter(&mut instrument, P::Release, 105.);
    parameter(&mut instrument, P::Pedal, 100.);
    instrument.note_on(65, 0, 3, 0.88, 0.);
    render(&mut instrument, 0.31);
    instrument.note_off(65, 0, 3);
    render(&mut instrument, 3.1);
    assert!(rms(&render(&mut instrument, 0.48)) > 0.008);
    parameter(&mut instrument, P::Pedal, 0.);
    render(&mut instrument, 0.37);
    assert!(rms(&render(&mut instrument, 0.25)) < 1e-5);
}

#[test]
#[ignore = "requires the licensed sample bank"]
fn short_vocal_takes_vary_with_velocity_and_repetition() {
    let mut instrument = engine("Deep Staccato Ah");
    parameter(&mut instrument, P::Room, 0.);
    instrument.note_on(46, 0, 1, 0.28, 0.);
    let quiet = render(&mut instrument, 0.44);
    instrument.reset();
    instrument.note_on(46, 0, 1, 0.89, 0.);
    let loud = render(&mut instrument, 0.44);
    assert!(rms(&loud) > rms(&quiet) * 2.8);
    instrument.note_off(46, 0, 1);
    instrument.note_on(46, 0, 2, 0.89, 0.);
    let alternate = render(&mut instrument, 0.44);
    let changed: Vec<_> = alternate.iter().zip(&loud).map(|(a, b)| a - b).collect();
    assert!(rms(&changed) > rms(&loud) * 0.28);
}
