use std::{
    path::PathBuf,
    sync::{Arc, OnceLock},
};

use crate::{
    bank::{Bank, Mapping},
    engine::Winds,
    patch::{Instrument, P, PARAMS, PRESETS, Patch, SOURCE_COUNT},
    profile::controller_parameter,
    vst::{decode, encode},
};

const RATE: usize = 48_000;
const AUDITION_KEYS: [i16; 26] = [
    74, 74, 84, 65, 67, 55, 79, 74, 69, 62, 76, 87, 62, 57, 69, 67, 57, 62, 69, 67, 67, 53, 55, 50,
    43, 42,
];

fn bank() -> &'static Arc<Bank> {
    static BANK: OnceLock<Arc<Bank>> = OnceLock::new();
    BANK.get_or_init(|| {
        let path = PathBuf::from(std::env::var_os("NOCTAVE_WINDS_TEST_BANK").unwrap());
        Bank::shared(&path).unwrap()
    })
}

fn engine(program: &str) -> Winds {
    let mut instrument = Winds::new(Arc::clone(bank()), RATE as f32);
    let index = PRESETS
        .iter()
        .position(|preset| preset.name == program)
        .unwrap();
    instrument.load_patch(Patch::from_program(index));
    instrument
}

fn set(instrument: &mut Winds, parameter: P, plain: f32) {
    instrument.parameter(
        parameter as usize,
        PARAMS[parameter as usize].normalized(plain),
    );
}

fn dry(instrument: &mut Winds) {
    set(instrument, P::Room, 0.);
    set(instrument, P::Echo, 0.);
}

fn capture(instrument: &mut Winds, seconds: f32) -> Vec<f32> {
    (0..(RATE as f32 * seconds).round() as usize)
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

fn tone(data: &[f32], midi: i16) -> f64 {
    let base = 440. * 2_f64.powf(f64::from(midi - 69) / 12.);
    (1..=4)
        .map(|harmonic| {
            let step = std::f64::consts::TAU * base * f64::from(harmonic) / RATE as f64;
            let (a, b) = data
                .iter()
                .enumerate()
                .fold((0., 0.), |(a, b), (index, sample)| {
                    let weight = (std::f64::consts::PI * index as f64 / data.len() as f64)
                        .sin()
                        .powi(2);
                    let (sin, cos) = (step * index as f64).sin_cos();
                    (
                        a + sin * f64::from(*sample) * weight,
                        b + cos * f64::from(*sample) * weight,
                    )
                });
            (a * a + b * b) / f64::from(harmonic)
        })
        .sum()
}

#[test]
fn factory_programs_are_distinct_and_round_trip() {
    assert_eq!(PRESETS.len(), 107);
    assert_eq!(Instrument::LABELS.len(), AUDITION_KEYS.len());
    for (index, preset) in PRESETS.iter().enumerate() {
        let mut patch = Patch::from_program(index);
        for (before, other) in PRESETS[..index].iter().enumerate() {
            assert_ne!(preset.name, other.name);
            assert_ne!(
                patch.0[1..],
                Patch::from_program(before).0[1..],
                "{}",
                preset.name
            );
        }
        assert!(patch.apply(P::Release as usize, 0.73));
        assert_eq!(decode(&encode(patch)), Some(patch));
        assert_eq!(patch.unit(P::Expression), 1.);
    }
    assert_eq!(controller_parameter(1), Some(P::Wheel));
    assert_eq!(controller_parameter(11), Some(P::Expression));
    assert_eq!(controller_parameter(64), Some(P::Pedal));
    assert_eq!(controller_parameter(129), Some(P::Bend));
}

#[test]
#[ignore = "requires the prepared CC0 sample bank"]
fn every_factory_preset_renders_through_note_release() {
    for (index, preset) in PRESETS.iter().enumerate() {
        let mut instrument = engine(preset.name);
        let patch = Patch::from_program(index);
        let key = AUDITION_KEYS[patch.plain(P::InstrumentA) as usize];
        assert_eq!(instrument.sample(), [0.; 2]);
        instrument.note_on(key, 0, 1, 0.86, 0.);
        let body = capture(&mut instrument, 1.85);
        assert!(rms(&body) > 0.0015, "Silent preset {}", preset.name);
        instrument.note_off(key, 0, 1);
        capture(&mut instrument, 0.60);
    }
}

#[test]
#[ignore = "requires the prepared CC0 sample bank"]
fn all_recording_groups_are_reachable_and_solos_follow_midi_pitch() {
    let mut used = [false; SOURCE_COUNT];
    for (index, pitch) in AUDITION_KEYS.into_iter().enumerate() {
        let instrument = Instrument::from_index(index);
        let records = instrument.recordings();
        for source in [
            Some(records.sustain),
            records.short,
            records.vibrato,
            records.fall,
            records.very_short,
        ]
        .into_iter()
        .flatten()
        {
            used[source] = true;
            assert!(
                bank()
                    .select(source, pitch as u8, 82, 0, Mapping::Extended)
                    .is_some()
            );
        }
        if index == Instrument::TromboneBuzz as usize {
            continue;
        }
        let mut engine = engine("Concert Flute");
        dry(&mut engine);
        set(&mut engine, P::InstrumentA, index as f32);
        set(&mut engine, P::InstrumentB, index as f32);
        engine.note_on(pitch, 0, 1, 0.75, 0.);
        capture(&mut engine, 0.26);
        let signal = capture(&mut engine, 0.28);
        let correct = tone(&signal, pitch);
        let adjacent = tone(&signal, pitch - 1).max(tone(&signal, pitch + 1));
        assert!(
            correct > 1.55 * adjacent && rms(&signal) > 0.004,
            "{instrument:?}, key {pitch}"
        );
    }
    assert!(used[1..].iter().all(|&used| used));
}

#[test]
#[ignore = "requires the prepared CC0 sample bank"]
fn clarinet_top_register_takes_are_mapped_to_their_sounding_note() {
    let mut instrument = engine("Concert Clarinet");
    dry(&mut instrument);
    instrument.note_on(90, 0, 1, 0.84, 0.);
    capture(&mut instrument, 0.35);
    let sample = capture(&mut instrument, 0.41);
    assert!(tone(&sample, 90) > 5. * tone(&sample, 89));
}

#[test]
#[ignore = "requires the prepared CC0 sample bank"]
fn velocity_breath_bend_and_expression_change_a_live_note() {
    let mut low = engine("Trumpet Studio");
    let mut high = engine("Trumpet Studio");
    for instrument in [&mut low, &mut high] {
        dry(instrument);
        set(instrument, P::Breath, 13.);
    }
    low.note_on(69, 0, 1, 0.21, 0.);
    high.note_on(69, 0, 1, 0.88, 0.);
    assert!(rms(&capture(&mut high, 0.68)) > rms(&capture(&mut low, 0.68)) * 3.);
    capture(&mut high, 2.6);
    let soft = capture(&mut high, 0.40);
    set(&mut high, P::Wheel, 100.);
    capture(&mut high, 0.18);
    let loud = capture(&mut high, 0.45);
    assert!(rms(&loud) > rms(&soft) * 1.43);
    set(&mut high, P::Bend, 100.);
    capture(&mut high, 0.24);
    let bent = capture(&mut high, 0.35);
    assert!(tone(&bent, 71) > tone(&bent, 69) * 2.5);
    set(&mut high, P::Expression, 0.);
    capture(&mut high, 0.25);
    assert!(rms(&capture(&mut high, 0.14)) < 1e-5);
}

#[test]
#[ignore = "requires the prepared CC0 sample bank"]
fn switches_select_distinct_short_articulations_and_repeat_takes() {
    let mut instrument = engine("War Tuba Solo");
    dry(&mut instrument);
    instrument.note_on(14, 0, 1, 1., 0.);
    assert_eq!(instrument.sample(), [0.; 2]);
    instrument.note_off(14, 0, 1);
    instrument.note_on(41, 0, 2, 0.84, 0.);
    let short = capture(&mut instrument, 0.75);
    assert!(rms(&short) > 0.006);
    assert!(rms(&capture(&mut instrument, 0.3)) < 1e-5);
    instrument.note_off(41, 0, 2);
    instrument.note_on(41, 0, 3, 0.84, 0.);
    let second = capture(&mut instrument, 0.75);
    let difference: Vec<_> = short.iter().zip(second).map(|(a, b)| a - b).collect();
    assert!(rms(&difference) > 0.003);
    instrument.note_off(41, 0, 3);
    instrument.note_on(12, 0, 4, 1., 0.);
    instrument.note_on(41, 0, 5, 0.9, 0.);
    capture(&mut instrument, 3.);
    assert!(rms(&capture(&mut instrument, 0.50)) > 0.012);
}

#[test]
#[ignore = "requires the prepared CC0 sample bank"]
fn pedal_hold_and_release_can_be_controlled_independently() {
    let mut instrument = engine("Concert Clarinet");
    dry(&mut instrument);
    set(&mut instrument, P::Pedal, 100.);
    set(&mut instrument, P::Hold, 240.);
    set(&mut instrument, P::Release, 2000.);
    instrument.note_on(62, 0, 1, 0.83, 0.);
    capture(&mut instrument, 0.4);
    instrument.note_off(62, 0, 1);
    capture(&mut instrument, 4.);
    let sustained = rms(&capture(&mut instrument, 0.24));
    assert!(sustained > 0.009);
    set(&mut instrument, P::Pedal, 0.);
    assert!(rms(&capture(&mut instrument, 0.23)) > sustained * 0.6);
    assert!(rms(&capture(&mut instrument, 0.48)) > sustained * 0.1);
    capture(&mut instrument, 2.5);
    assert!(rms(&capture(&mut instrument, 0.2)) < 1e-5);
}

#[test]
#[ignore = "requires the prepared CC0 sample bank"]
fn solo_legato_returns_to_the_older_note_and_releases_it() {
    let mut instrument = engine("Clarinet Chalumeau");
    dry(&mut instrument);
    set(&mut instrument, P::Release, 150.);
    instrument.note_on(60, 0, 17, 0.83, 0.);
    capture(&mut instrument, 0.32);
    instrument.note_on(64, 0, 18, 0.84, 0.);
    capture(&mut instrument, 0.22);
    let higher = capture(&mut instrument, 0.33);
    assert!(tone(&higher, 64) > tone(&higher, 60) * 3.);
    instrument.note_off(64, 0, 18);
    capture(&mut instrument, 0.22);
    let lower = capture(&mut instrument, 0.33);
    assert!(tone(&lower, 60) > tone(&lower, 64) * 3.);
    instrument.note_off(60, 0, 17);
    capture(&mut instrument, 0.45);
    assert!(rms(&capture(&mut instrument, 0.24)) < 1e-5);
}

#[test]
#[ignore = "requires the prepared CC0 sample bank"]
fn dense_polyphony_releases_all_voices_after_stealing() {
    let mut instrument = engine("Studio Woodwinds");
    dry(&mut instrument);
    set(&mut instrument, P::Release, 66.);
    for id in 0..138 {
        instrument.note_on(56 + (id % 27) as i16, 0, id, 0.76, 0.);
        instrument.sample();
    }
    assert!(rms(&capture(&mut instrument, 0.3)) > 0.01);
    for id in 0..138 {
        instrument.note_off(56 + (id % 27) as i16, 0, id);
    }
    capture(&mut instrument, 0.38);
    assert!(rms(&capture(&mut instrument, 0.17)) < 1e-5);
}
