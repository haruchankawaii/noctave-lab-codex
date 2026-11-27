use std::{
    path::PathBuf,
    sync::{Arc, OnceLock},
};

use crate::{
    bank::Bank,
    engine::Keys,
    patch::{P, PARAMS, PRESETS, Patch, Playback, SOUNDS},
};

const RATE: usize = 48_000;

fn program(name: &str) -> usize {
    PRESETS
        .iter()
        .position(|preset| preset.name == name)
        .unwrap()
}

fn engine(name: &str) -> Keys {
    static BANK: OnceLock<Arc<Bank>> = OnceLock::new();
    let bank = BANK.get_or_init(|| {
        let path = PathBuf::from(std::env::var_os("NOCTAVE_AMBIENT_KEYS_TEST_BANK").unwrap());
        Bank::shared(&path).unwrap()
    });
    let mut engine = Keys::new(Arc::clone(bank), RATE as f32);
    engine.load_patch(Patch::from_program(program(name)));
    engine
}

fn set(instrument: &mut Keys, parameter: P, value: f32) {
    let index = parameter as usize;
    instrument.parameter(index, PARAMS[index].normalized(value));
}

fn capture(instrument: &mut Keys, seconds: f32) -> Vec<f32> {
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

fn rms(audio: &[f32]) -> f32 {
    (audio.iter().map(|value| value * value).sum::<f32>() / audio.len() as f32).sqrt()
}

fn tone_energy(audio: &[f32], frequency: f32) -> f32 {
    let radians = std::f32::consts::TAU * frequency / RATE as f32;
    let (a, b) = audio
        .iter()
        .enumerate()
        .fold((0., 0.), |(a, b), (index, sample)| {
            let window = (std::f32::consts::PI * index as f32 / audio.len() as f32)
                .sin()
                .powi(2);
            let (sin, cos) = (index as f32 * radians).sin_cos();
            (a + sin * sample * window, b + cos * sample * window)
        });
    a * a + b * b
}

#[test]
fn preset_names_and_settings_are_unique() {
    assert_eq!(PRESETS.len(), 72);
    assert_eq!(SOUNDS.len() - 1, 36);
    for (index, preset) in PRESETS.iter().enumerate() {
        let shape = Patch::from_program(index);
        for (prior, other) in PRESETS[..index].iter().enumerate() {
            assert_ne!(other.name, preset.name);
            assert_ne!(Patch::from_program(prior).0[1..], shape.0[1..]);
        }
    }
}

#[test]
#[ignore = "requires the licensed sample bank"]
fn every_preset_renders_at_a_chromatic_or_native_key() {
    for preset in PRESETS {
        let mut instrument = engine(preset.name);
        assert_eq!(instrument.sample(), [0., 0.]);
        instrument.note_on(62, 0, 1, 0.88, 0.);
        let audio = capture(&mut instrument, 1.65);
        assert!(rms(&audio) > 0.002, "Silent preset: {}", preset.name);
    }
}

#[test]
#[ignore = "requires the licensed sample bank"]
fn sample_roots_and_pitch_bend_follow_midi() {
    let expected = 440. * 2.0_f32.powf((60. - 69.) / 12.);
    for name in [
        "Mustel Celesta",
        "Soft Vibraphone",
        "Concert Harp",
        "Bowed Vibraphone",
    ] {
        let mut instrument = engine(name);
        instrument.note_on(60, 0, 1, 0.8, 0.);
        let audio = capture(&mut instrument, 1.05);
        let audio = &audio[RATE / 8..];
        let tuned = tone_energy(audio, expected);
        for alternate in [expected * 0.941, expected * 1.06, expected * 0.5] {
            assert!(tuned > tone_energy(audio, alternate) * 2., "{name}");
        }
    }
    let mut instrument = engine("Soft Vibraphone");
    instrument.note_on(60, 0, 1, 0.92, 0.);
    capture(&mut instrument, 0.29);
    set(&mut instrument, P::Bend, 100.);
    let part = capture(&mut instrument, 0.6);
    assert!(
        tone_energy(&part[RATE / 12..], expected * 2.0_f32.powf(2. / 12.))
            > tone_energy(&part[RATE / 12..], expected) * 8.
    );
}

#[test]
#[ignore = "requires the licensed sample bank"]
fn velocity_and_alternate_kalimba_takes_change_the_output() {
    let mut instrument = engine("Studio Kalimba");
    instrument.note_on(64, 0, 1, 0.24, 0.);
    let quiet = capture(&mut instrument, 0.25);
    instrument.reset();
    instrument.note_on(64, 0, 1, 0.88, 0.);
    let loud = capture(&mut instrument, 0.25);
    assert!(rms(&loud) > 3.2 * rms(&quiet));
    instrument.note_off(64, 0, 1);
    capture(&mut instrument, 0.8);
    instrument.note_on(64, 0, 2, 0.88, 0.);
    let alternate = capture(&mut instrument, 0.25);
    let difference: Vec<_> = loud.iter().zip(alternate).map(|(a, b)| a - b).collect();
    assert!(rms(&difference) > rms(&loud) * 0.2);
}

#[test]
#[ignore = "requires the licensed sample bank"]
fn manual_hold_and_cc64_keep_the_loop_audible() {
    let test = |hold, pedal| {
        let mut instrument = engine("Bowed Vibraphone");
        set(&mut instrument, P::Hold, hold);
        set(&mut instrument, P::Release, 100.);
        if pedal {
            set(&mut instrument, P::Pedal, 100.);
        }
        instrument.note_on(69, 0, 3, 0.85, 0.);
        capture(&mut instrument, 0.6);
        instrument.note_off(69, 0, 3);
        capture(&mut instrument, 1.1);
        let after_release = rms(&capture(&mut instrument, 0.31));
        set(&mut instrument, P::Pedal, 0.);
        capture(&mut instrument, 3.1);
        assert!(rms(&capture(&mut instrument, 0.13)) < 1e-5);
        after_release
    };
    assert!(test(0., false) < 1e-5);
    assert!(test(2600., false) > 0.006);
    assert!(test(0., true) > 0.006);
}

#[test]
#[ignore = "requires the licensed sample bank"]
fn modes_and_long_room_behave_independently() {
    let mut handpan = engine("D Minor Handpan");
    handpan.note_on(61, 0, 1, 0.9, 0.);
    assert_eq!(handpan.sample(), [0., 0.]);
    set(&mut handpan, P::Mode, Playback::Chromatic as usize as f32);
    handpan.note_on(61, 0, 2, 0.9, 0.);
    assert!(rms(&capture(&mut handpan, 0.3)) > 0.006);

    let mut celestial = engine("Celestial");
    celestial.note_on(64, 0, 1, 0.9, 0.);
    capture(&mut celestial, 0.22);
    celestial.note_off(64, 0, 1);
    capture(&mut celestial, 4.1);
    let tail = rms(&capture(&mut celestial, 0.6));
    assert!(tail > 0.00002, "Celestial tail {tail}");
}
