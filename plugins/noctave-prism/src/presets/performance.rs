use super::voicing::VOICES;
use crate::params::{P, Patch};

// Pattern, clock, gate, depth and swing. Intervals are relative to a played note.
// The Motion bank is deliberately distinct from the drone/texture bank.
#[rustfmt::skip]
const RHYTHM:[[u8;5];32]=[
    [1,2,81,96,0],[7,4,84,83,0],[8,2,49,96,9],[3,2,71,97,0],
    [2,4,58,92,8],[4,2,77,84,2],[10,3,68,80,0],[5,5,82,65,0],
    [7,2,54,97,0],[3,4,64,83,9],[2,2,86,98,17],[6,3,69,91,0],
    [9,2,59,94,0],[11,4,79,87,0],[1,4,75,90,0],[5,2,55,98,0],
    [8,2,64,88,14],[12,4,74,76,0],[7,3,71,95,0],[1,2,85,79,0],
    [9,3,63,80,0],[5,1,62,76,0],[4,4,86,82,3],[2,2,76,95,8],
    [1,4,58,90,15],[10,2,69,82,3],[3,3,71,88,0],[5,4,77,77,0],
    [8,2,66,98,0],[10,4,52,91,7],[12,5,83,78,0],[9,2,63,90,5],
];
pub(super) fn design(mut p: Patch, cat: usize, id: usize) -> Patch {
    let [table, semi, level, position, contour, punch] = VOICES[id].map(f32::from);
    let [width, drive, glue, air, travel, clock, body]: [f32; 7] = match cat {
        0 => [3., 38., 47., 2., 41., 155., 70.],
        1 => [17., 17., 45., 2.4, 28., 380., 56.],
        2 => [6., 7., 18., 1.4, 15., 360., 38.],
        3 => [8., 13., 29., 2.2, 31., 167., 44.],
        4 => [22., 4., 25., 1.7, 36., 3900., 52.],
        5 => [11., 16., 48., 1.9, 39., 670., 45.],
        6 => [19., 6., 32., 1.5, 54., 3100., 48.],
        _ => [13., 27., 52., 2., 45., 455., 54.],
    };
    let strike = contour < -80.;
    let percussive = matches!(cat, 0 | 2 | 3 | 7);
    let scan = if cat == 5 {
        10.
    } else if strike {
        1.
    } else {
        3.
    };
    let low = semi < 0. || (cat == 0 && semi == 0.);
    let original = p;
    let value = |param| original.get(param);
    p.set_many(&[
        (P::TableC, table),
        (P::LevelC, level),
        (P::SemiC, semi),
        (P::MorphC, position),
        (P::ContourC, contour),
        (
            P::SplitC,
            if low {
                0.
            } else {
                width * (0.6 + level / 110.)
            },
        ),
        (
            P::FineC,
            if low || cat == 2 {
                0.
            } else {
                (position - 50.) * 0.064
            },
        ),
        (
            P::TimeC,
            clock * if strike { 0.47 } else { 0.8 + position * 0.008 },
        ),
        (P::Punch, punch),
        (
            P::PunchTime,
            if cat == 7 {
                25. + position * 0.95
            } else if cat == 1 {
                52.
            } else {
                9. + level * 0.13
            },
        ),
        (P::Parallel, [18., 56., 49., 44., 71., 32., 62., 34.][cat]),
        (P::Color, drive),
        (P::Glue, glue),
        (P::Air, air),
        (P::Src5, scan),
        (P::Dst5, 7.),
        (P::Mod5, if position > 58. { -travel } else { travel }),
        // The four performance controls always have a destination even on old sounds.
        (P::Src3, 6.),
        (P::Dst3, 0.),
        (P::Mod3, if value(P::Filter) == 2. { -30. } else { 36. }),
        (P::Src4, 5.),
        (P::Dst4, 2.),
        (P::Mod4, if value(P::MorphB) > 50. { -61. } else { 61. }),
        (P::Src6, 7.),
        (P::Dst6, 1.),
        (P::Mod6, if value(P::MorphA) > 49. { -52. } else { 52. }),
        (P::Src7, 8.),
        (P::Dst7, 8.),
        (P::Mod7, -level),
        (P::Src8, 9.),
        (P::Dst8, 10.),
        (P::Mod8, body.min(91. - value(P::Resonance))),
        (P::Macro1, 0.),
        (P::Macro2, 0.),
        (P::Macro3, 0.),
        (P::Macro4, 0.),
        (
            P::BassMono,
            if cat == 0 {
                154.
            } else {
                value(P::BassMono).max(92.)
            },
        ),
        (
            P::StereoWidth,
            if matches!(cat, 1 | 4 | 6) {
                value(P::StereoWidth).max(119.)
            } else {
                value(P::StereoWidth)
            },
        ),
        (
            P::Output,
            (value(P::Output) + 2.).min(-2.) + f32::from(super::voicing::TRIM_DB10[id]) * 0.1,
        ),
    ]);
    if percussive && strike {
        p.set(P::Attack, value(P::Attack).min(2.6));
    }
    if cat == 0 {
        p.set_many(&[
            (P::PhaseRandom, if value(P::Unison) > 1. { 70. } else { 0. }),
            (P::Release, value(P::Release).min(172.)),
            (P::Attack, value(P::Attack).min(4.)),
            (P::Sub, value(P::Sub).max(25.)),
        ]);
    }
    if value(P::Dst2) == 4. && cat < 7 {
        // Keep pitch vibrato within roughly +/- 10 cents on pitched voices.
        p.set(P::Mod2, value(P::Mod2).clamp(-0.82, 0.82));
    }
    if cat == 1 {
        p.set_many(&[
            (P::Delay, value(P::Delay).max(13.)),
            (P::Space, value(P::Space).max(14.)),
            (P::Release, value(P::Release).clamp(130., 480.)),
        ]);
    }
    if cat == 5 {
        let [pat, rate, gate, depth, swing] =
            RHYTHM[if id < 64 { id - 40 } else { id - 184 + 8 }].map(f32::from);
        p.set_many(&[
            (P::Pattern, pat),
            (P::Division, rate),
            (P::Gate, gate),
            (P::Depth, depth),
            (P::Swing, swing),
            (P::Mod2, value(P::Mod2) * 0.42),
            (P::Sustain, value(P::Sustain).max(67.)),
            (P::Delay, value(P::Delay).clamp(10., 29.)),
            (P::Release, value(P::Release).min(220.)),
        ]);
    }
    match id {
        0 | 68 | 80 | 237 => p.set_many(&[
            (P::Sub, 53.),
            (P::Color, 21.),
            (P::Glue, 28.),
            (P::LevelA, 85.),
            (P::PhaseRandom, 0.),
        ]),
        3 | 67 | 85 => p.set_many(&[
            (P::Lfo2Clock, 3.),
            (P::Lfo2Shape, 1.),
            (P::Mod5, 45.),
            (P::Color, 51.),
        ]),
        4 | 65 => p.set_many(&[
            (P::Unison, 5.),
            (P::Width, 72.),
            (P::Detune, 23.),
            (P::SplitC, 9.),
            (P::Cutoff, 2200.),
        ]),
        8 | 88 | 100 | 107 => p.set_many(&[
            (P::Unison, 7.),
            (P::Detune, 19.),
            (P::Width, 96.),
            (P::PhaseRandom, 83.),
            (P::LevelA, 80.),
            (P::WarpAmount, 7.),
            (P::FilterDrive, 3.),
            (P::Color, 12.),
            (P::Attack, 7.),
            (P::LevelB, 48.),
            (P::LevelC, 83.),
            (P::SplitC, 28.),
            (P::Delay, 24.),
            (P::Space, 23.),
            (P::Punch, -0.35),
            (P::Chorus, 18.),
            (P::Sustain, 84.),
            (P::Cutoff, value(P::Cutoff).max(5200.)),
        ]),
        32 | 160 | 165 | 168 => p.set_many(&[
            (P::Space, 39.),
            (P::Room, 87.),
            (P::ReverbDiffusion, 81.),
            (P::Release, 3400.),
            (P::Chorus, 27.),
            (P::Lfo2Clock, 6.),
        ]),
        _ => {}
    }
    p.set(P::Mod7, -p.get(P::LevelC));
    p
}
