use super::*;
use crate::{params::ROUTES, presets::factory, synth::Engine};

#[test]
fn note_clock_follows_tempo_swing_and_retrigger() {
    let mut p = Patch::defaults();
    p.set(P::Pattern, 3.);
    p.set(P::Division, 2.);
    for (rate, bpm, swing) in [
        (44100., 100., 0.),
        (48000., 120., 0.25),
        (96000., 160., 0.1),
    ] {
        p.set(P::Swing, 100. * swing);
        let c = Layer::new(p, rate);
        let mut voice = Motion::start();
        let expected = rate * (60. / bpm) * (1. + swing) / 4.;
        let first = (0..rate as i32)
            .find(|_| voice.clock(&c, rate, 60. / bpm).0 > 0.)
            .unwrap();
        assert!((first as f32 - expected).abs() < 1.1);
        assert_eq!(Motion::start().clock(&c, rate, 60. / bpm).0, 0.);
        let mut off = c;
        off.depth = 0.;
        assert_eq!(voice.clock(&off, rate, 60. / bpm), (0., 1., 0.));
    }
}

#[test]
fn factory_performance_controls_reach_their_targets() {
    for preset in factory() {
        for p in preset.editions {
            assert!(p.get(P::LevelC) > 0.);
            for input in 5..=9 {
                assert!(
                    ROUTES.iter().any(|&[src, dst, amount]| {
                        p.get(src) as usize == input
                            && p.get(amount).abs() > 0.
                            && (input != 5 || p.get(dst) != 6.)
                    }),
                    "{} source {input}",
                    preset.name
                );
            }
            assert!((p.get(P::LevelC) + p.get(P::Mod7)).abs() < 0.01);
        }
    }
}
#[test]
fn stereo_layer_sounds_alone_and_stays_finite_under_voice_stealing() {
    for rate in [44100., 48000., 96000.] {
        let mut e = Engine::new(rate);
        let mut p = Patch::defaults();
        p.set_many(&[
            (P::LevelA, 0.),
            (P::LevelB, 0.),
            (P::Noise, 0.),
            (P::Sub, 0.),
            (P::LevelC, 89.),
            (P::SplitC, 27.),
            (P::Parallel, 100.),
            (P::Glue, 81.),
            (P::Color, 87.),
            (P::Air, 6.),
        ]);
        e.set_patch(p);
        e.note_on(60, 0, 1, 0.85, 0.);
        let mut max = 0_f32;
        for _ in 0..9000 {
            let [l, r] = e.sample();
            max = max.max((l - r).abs());
        }
        assert!(max > 0.001);
        p.set_many(&[
            (P::Pattern, 11.),
            (P::SemiC, 36.),
            (P::TableC, 11.),
            (P::LevelA, 100.),
            (P::Unison, 7.),
        ]);
        e.set_patch(p);
        for i in 0..31 {
            e.note_on(32 + i * 3, 0, 10 + i32::from(i), 1., 0.);
            for _ in 0..256 {
                assert!(
                    e.sample()
                        .into_iter()
                        .all(|v| v.is_finite() && v.abs() <= 1.)
                );
            }
        }
        e.reset();
        for _ in 0..1024 {
            assert_eq!(e.sample(), [0., 0.]);
        }
    }
}
