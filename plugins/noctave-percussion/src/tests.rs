use std::{
    path::PathBuf,
    sync::{Arc, OnceLock},
};

use crate::{
    bank::{Bank, Mapping},
    engine::Percussion,
    patch::{Articulation, Layout, P, PARAMS, PRESETS, Patch, SOURCE_COUNT, Sound},
    profile::controller_parameter,
    vst::{decode, encode},
};

const RATE: usize = 48_000;

fn bank() -> &'static Arc<Bank> {
    static BANK: OnceLock<Arc<Bank>> = OnceLock::new();
    BANK.get_or_init(|| {
        let path = PathBuf::from(std::env::var_os("NOCTAVE_PERCUSSION_TEST_BANK").unwrap());
        Bank::shared(&path).unwrap()
    })
}

fn engine(program: &str) -> Percussion {
    let mut player = Percussion::new(Arc::clone(bank()), RATE as f32);
    let index = PRESETS
        .iter()
        .position(|preset| preset.name == program)
        .unwrap();
    player.load_patch(Patch::from_program(index));
    player
}

fn set(player: &mut Percussion, parameter: P, plain: f32) {
    player.parameter(
        parameter as usize,
        PARAMS[parameter as usize].normalized(plain),
    );
}

fn dry(player: &mut Percussion) {
    set(player, P::Room, 0.);
    set(player, P::Echo, 0.);
}

fn render(player: &mut Percussion, seconds: f32) -> Vec<f32> {
    (0..(RATE as f32 * seconds).round() as usize)
        .map(|_| {
            let [left, right] = player.sample();
            assert!(
                left.is_finite() && right.is_finite() && left.abs() <= 0.99 && right.abs() <= 0.99
            );
            (left + right) * 0.5
        })
        .collect()
}

fn rms(samples: &[f32]) -> f32 {
    (samples.iter().map(|x| x * x).sum::<f32>() / samples.len() as f32).sqrt()
}

fn pitch_energy(samples: &[f32], midi: u8) -> f64 {
    let frequency = 440. * 2_f64.powf((f64::from(midi) - 69.) / 12.);
    [1., 1.5, 2.]
        .into_iter()
        .map(|partial| {
            let step = std::f64::consts::TAU * frequency * partial / RATE as f64;
            let (s, c) = samples
                .iter()
                .enumerate()
                .fold((0., 0.), |(s, c), (i, sample)| {
                    let window = (std::f64::consts::PI * i as f64 / samples.len() as f64)
                        .sin()
                        .powi(2);
                    let (sin, cos) = (step * i as f64).sin_cos();
                    (
                        s + f64::from(*sample) * window * sin,
                        c + f64::from(*sample) * window * cos,
                    )
                });
            (s * s + c * c) / partial
        })
        .sum()
}

#[test]
fn factory_programs_are_distinct_and_host_state_round_trips() {
    assert_eq!(PRESETS.len(), 109);
    for (index, preset) in PRESETS.iter().enumerate() {
        let mut patch = Patch::from_program(index);
        for (before, other) in PRESETS[..index].iter().enumerate() {
            assert_ne!(other.name, preset.name);
            assert_ne!(
                patch.0[1..],
                Patch::from_program(before).0[1..],
                "{}",
                preset.name
            );
        }
        patch.apply(P::Damping as usize, 0.173);
        patch.apply(P::Release as usize, 0.614);
        assert_eq!(decode(&encode(patch)), Some(patch));
        assert_eq!(patch.unit(P::Expression), 1.);
    }
    assert_eq!(controller_parameter(1), Some(P::Wheel));
    assert_eq!(controller_parameter(11), Some(P::Expression));
    assert_eq!(controller_parameter(64), Some(P::Pedal));
    assert_eq!(controller_parameter(129), Some(P::Bend));
}

#[test]
#[ignore = "requires the prepared recording bank"]
fn all_presets_and_recording_sources_play_in_their_intended_register() {
    let mut seen = [false; SOURCE_COUNT];
    for &sound in Sound::VALUES {
        let rec = sound.recordings();
        for source in [rec.hit, rec.alternate, rec.roll, rec.muted]
            .into_iter()
            .chain(rec.swell)
        {
            if source > 0 {
                seen[source] = true;
                assert!(
                    bank()
                        .select(source, 49, 91, 0, Mapping::Chromatic)
                        .is_some()
                );
            }
        }
    }
    assert!(seen[1..].iter().all(|played| *played));
    assert!(
        bank()
            .select(24, 60, 90, 0, Mapping::Chromatic)
            .unwrap()
            .frames
            > 6 * 44_100
    );
    for (index, preset) in PRESETS.iter().enumerate() {
        let patch = Patch::from_program(index);
        let layout = Layout::from_index(patch.plain(P::Layout) as usize);
        let sound = Sound::from_index(patch.plain(P::SoundA) as usize);
        let art = Articulation::from_index(patch.plain(P::Articulation) as usize);
        let mut player = engine(preset.name);
        let key = if layout == Layout::Solo && sound == Sound::Timpani {
            48
        } else {
            60
        };
        assert_eq!(player.sample(), [0.; 2]);
        player.note_on(key, 0, 1, 0.88, 0.);
        let time = if matches!(
            art,
            Articulation::Swell | Articulation::Alternate | Articulation::Reverse
        ) {
            8.4
        } else {
            3.0
        };
        let audio = render(&mut player, time);
        assert!(rms(&audio) > 0.001, "Silent preset {}", preset.name);
        player.note_off(key, 0, 1);
        render(&mut player, 0.21);
    }
}

#[test]
#[ignore = "requires the prepared recording bank"]
fn timpani_hits_and_recorded_rolls_follow_midi_pitch() {
    let mut strike = engine("Concert Timpani");
    dry(&mut strike);
    for (index, key) in [38, 43, 49, 55, 58].into_iter().enumerate() {
        strike.reset();
        strike.note_on(i16::from(key), 0, index as i32, 0.88, 0.);
        render(&mut strike, 0.12);
        let audio = render(&mut strike, 0.4);
        let correct = pitch_energy(&audio, key);
        assert!(
            correct > pitch_energy(&audio, key - 2) * 2.,
            "Strike key {key}"
        );
    }
    let mut roll = engine("Timpani Concert Roll");
    dry(&mut roll);
    roll.note_on(48, 0, 90, 0.81, 0.);
    render(&mut roll, 2.4);
    let audio = render(&mut roll, 0.6);
    assert!(pitch_energy(&audio, 48) > pitch_energy(&audio, 45) * 2.);
    assert!(rms(&audio) > 0.011);
    roll.note_off(48, 0, 90);
    render(&mut roll, 1.2);
    assert!(rms(&render(&mut roll, 0.2)) < 1e-5);
}

#[test]
#[ignore = "requires the prepared recording bank"]
fn taiko_uses_distinct_recordings_between_repeats_and_velocity_layers() {
    let mut player = engine("Taiko One Close");
    dry(&mut player);
    let mut capture = |velocity| {
        player.note_on(36, 0, 4, velocity, 0.);
        let body = render(&mut player, 0.42);
        player.note_off(36, 0, 4);
        render(&mut player, 4.2);
        body
    };
    let low = capture(0.25);
    let first = capture(0.94);
    let second = capture(0.94);
    assert!(rms(&first) > rms(&low) * 2.2);
    let difference: Vec<_> = first.iter().zip(second).map(|(a, b)| a - b).collect();
    assert!(rms(&difference) > 0.009);
}

#[test]
#[ignore = "requires the prepared recording bank"]
fn keyswitch_roll_starts_from_real_hits_and_releases_after_the_pedal() {
    let mut player = engine("Deep Taiko");
    dry(&mut player);
    set(&mut player, P::Pedal, 100.);
    player.note_on(15, 0, 1, 0.99, 0.);
    assert_eq!(player.sample(), [0.; 2]);
    player.note_off(15, 0, 1);
    player.note_on(36, 0, 11, 0.86, 0.);
    render(&mut player, 0.42);
    player.note_off(36, 0, 11);
    assert!(rms(&render(&mut player, 1.4)) > 0.018);
    set(&mut player, P::Wheel, 100.);
    assert!(rms(&render(&mut player, 1.2)) > 0.020);
    set(&mut player, P::Pedal, 0.);
    render(&mut player, 0.78);
    assert!(rms(&render(&mut player, 0.3)) < 1e-5);
}

#[test]
#[ignore = "requires the prepared recording bank"]
fn short_and_long_cymbal_swells_are_distinct_recorded_performances() {
    let mut short = engine("Cymbal Swell Short");
    let mut long = engine("Cymbal Swell Long");
    for player in [&mut short, &mut long] {
        dry(player);
        player.note_on(60, 0, 3, 0.86, 0.);
        player.note_off(60, 0, 3);
    }
    let short_body = render(&mut short, 3.);
    let long_early = render(&mut long, 3.);
    assert!(rms(&short_body) > rms(&long_early) * 1.25);
    render(&mut long, 2.8);
    let long_peak = render(&mut long, 1.45);
    assert!(rms(&long_peak) > rms(&long_early) * 1.7);
}

#[test]
#[ignore = "requires the prepared recording bank"]
fn a_damped_cymbal_hit_chokes_only_cymbals_on_its_channel() {
    let mut choked = engine("Studio Orchestra Kit");
    let mut ringing = engine("Studio Orchestra Kit");
    let mut other_channel = engine("Studio Orchestra Kit");
    for (player, channel) in [(&mut choked, 0), (&mut ringing, 0), (&mut other_channel, 1)] {
        dry(player);
        player.note_on(62, channel, 1, 0.95, 0.);
        player.note_off(62, channel, 1);
        render(player, 0.35);
    }
    choked.note_on(61, 0, 2, 0.8, 0.);
    other_channel.note_on(61, 0, 2, 0.8, 0.);
    render(&mut choked, 0.54);
    render(&mut ringing, 0.54);
    render(&mut other_channel, 0.54);
    let baseline = rms(&render(&mut ringing, 0.28));
    assert!(baseline > 0.015);
    assert!(rms(&render(&mut other_channel, 0.28)) > baseline * 0.98);
    assert!(rms(&render(&mut choked, 0.28)) < 1e-4);
}
