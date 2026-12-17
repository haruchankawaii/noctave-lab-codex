use std::sync::OnceLock;

use crate::params::{EDITIONS, P, PARAMS, Patch};

mod collection;
mod performance;
mod voicing;

pub(crate) const CATEGORIES: &[&str] = &[
    "Bass", "Lead", "Keys", "Pluck", "Pad", "Motion", "Texture", "Synth FX",
];

struct Recipe {
    name: &'static str,
    tables: [f32; 2],
    morph: [f32; 2],
    interval: f32,
    cutoff: f32,
    resonance: f32,
    warp: [f32; 2],
}

const fn r(
    name: &'static str,
    a: [f32; 2],
    b: [f32; 2],
    interval: f32,
    tone: [f32; 2],
    warp: [f32; 2],
) -> Recipe {
    Recipe {
        name,
        tables: [a[0], b[0]],
        morph: [a[1], b[1]],
        interval,
        cutoff: tone[0],
        resonance: tone[1],
        warp,
    }
}

// Each line defines a different oscillator pair, voicing, filter and warp.
// The category supplies the role's envelope and playing characteristics.
const RECIPES: [[Recipe; 8]; 8] = [
    [
        r("Carbon Sub", [0., 2.], [1., 11.], 0., [780., 6.], [0., 0.]),
        r(
            "Cold Piston",
            [3., 42.],
            [0., 58.],
            -12.,
            [2050., 28.],
            [1., 28.],
        ),
        r(
            "Grit Rail",
            [7., 24.],
            [5., 70.],
            0.,
            [3200., 12.],
            [2., 23.],
        ),
        r(
            "Vowel Engine",
            [2., 68.],
            [6., 36.],
            -12.,
            [1460., 33.],
            [1., 41.],
        ),
        r(
            "Concrete Reese",
            [5., 79.],
            [7., 49.],
            0.,
            [2420., 14.],
            [0., 0.],
        ),
        r(
            "Wire Pick",
            [6., 36.],
            [3., 16.],
            12.,
            [1850., 22.],
            [3., 37.],
        ),
        r(
            "Night Stab",
            [1., 62.],
            [4., 19.],
            7.,
            [950., 42.],
            [0., 0.],
        ),
        r(
            "Low Current",
            [4., 40.],
            [0., 5.],
            -12.,
            [510., 8.],
            [2., 9.],
        ),
    ],
    [
        r(
            "Pale Comet",
            [5., 73.],
            [0., 60.],
            12.,
            [7500., 10.],
            [0., 0.],
        ),
        r(
            "Chrome Bow",
            [3., 60.],
            [6., 73.],
            0.,
            [5000., 22.],
            [1., 42.],
        ),
        r(
            "Thread Cutter",
            [7., 79.],
            [0., 31.],
            -12.,
            [11300., 17.],
            [2., 25.],
        ),
        r(
            "Copper Pipe",
            [6., 20.],
            [1., 52.],
            0.,
            [3300., 30.],
            [0., 0.],
        ),
        r(
            "Hollow Ladder",
            [1., 82.],
            [3., 44.],
            7.,
            [6300., 50.],
            [3., 48.],
        ),
        r(
            "Helium Voice",
            [2., 35.],
            [4., 16.],
            12.,
            [5140., 27.],
            [1., 16.],
        ),
        r(
            "Ion Blade",
            [0., 90.],
            [5., 47.],
            0.,
            [4800., 18.],
            [1., 27.],
        ),
        r(
            "Frost Flare",
            [4., 51.],
            [7., 27.],
            12.,
            [8500., 38.],
            [2., 14.],
        ),
    ],
    [
        r(
            "Window Rhodes",
            [0., 9.],
            [3., 24.],
            12.,
            [2900., 8.],
            [2., 14.],
        ),
        r(
            "Pearl Mallet",
            [3., 9.],
            [0., 2.],
            19.,
            [9600., 12.],
            [3., 36.],
        ),
        r(
            "Paper Organ",
            [5., 18.],
            [0., 10.],
            12.,
            [5500., 7.],
            [0., 0.],
        ),
        r(
            "Porcelain Tines",
            [1., 8.],
            [7., 12.],
            12.,
            [3400., 20.],
            [2., 26.],
        ),
        r(
            "Old Reed Hall",
            [6., 44.],
            [1., 38.],
            0.,
            [2800., 26.],
            [0., 0.],
        ),
        r(
            "Soft Mantle",
            [4., 21.],
            [2., 25.],
            7.,
            [4400., 13.],
            [0., 0.],
        ),
        r(
            "Vapor Celeste",
            [7., 26.],
            [3., 41.],
            19.,
            [7200., 15.],
            [1., 19.],
        ),
        r(
            "Canvas Piano",
            [2., 39.],
            [6., 13.],
            12.,
            [3700., 21.],
            [0., 0.],
        ),
    ],
    [
        r(
            "Nylon Spark",
            [6., 15.],
            [0., 8.],
            12.,
            [6300., 23.],
            [0., 0.],
        ),
        r(
            "Snap Prism",
            [7., 53.],
            [5., 75.],
            0.,
            [8400., 17.],
            [1., 40.],
        ),
        r(
            "Copper Zither",
            [1., 30.],
            [3., 53.],
            7.,
            [4950., 36.],
            [3., 23.],
        ),
        r(
            "Pocket Bell",
            [0., 8.],
            [3., 68.],
            19.,
            [12000., 9.],
            [2., 31.],
        ),
        r(
            "Glass Drip",
            [4., 69.],
            [7., 39.],
            12.,
            [7100., 10.],
            [3., 16.],
        ),
        r(
            "Cork Strings",
            [2., 17.],
            [6., 33.],
            0.,
            [2100., 33.],
            [0., 0.],
        ),
        r(
            "Violet Chime",
            [5., 44.],
            [3., 18.],
            19.,
            [10900., 28.],
            [0., 0.],
        ),
        r(
            "Tin Rain",
            [7., 84.],
            [1., 29.],
            -12.,
            [5650., 25.],
            [2., 19.],
        ),
    ],
    [
        r(
            "Glacier Choir",
            [2., 57.],
            [4., 67.],
            12.,
            [3900., 16.],
            [0., 0.],
        ),
        r(
            "Satin Horizon",
            [5., 68.],
            [0., 43.],
            0.,
            [4600., 10.],
            [0., 0.],
        ),
        r(
            "Blue Silt",
            [1., 47.],
            [6., 22.],
            -12.,
            [1800., 25.],
            [1., 23.],
        ),
        r(
            "Lumen Drift",
            [4., 43.],
            [3., 13.],
            7.,
            [7400., 20.],
            [3., 24.],
        ),
        r(
            "Angel Wire",
            [7., 28.],
            [2., 40.],
            12.,
            [6200., 13.],
            [2., 16.],
        ),
        r(
            "Brass Fog",
            [6., 70.],
            [5., 35.],
            0.,
            [1830., 28.],
            [0., 0.],
        ),
        r(
            "Orbit Cloth",
            [3., 31.],
            [1., 64.],
            7.,
            [3100., 38.],
            [1., 34.],
        ),
        r(
            "White Iridescence",
            [0., 72.],
            [4., 16.],
            19.,
            [8800., 8.],
            [0., 0.],
        ),
    ],
    [
        r(
            "Neon Gate",
            [5., 73.],
            [7., 38.],
            0.,
            [3400., 16.],
            [1., 31.],
        ),
        r(
            "Liquid Gear",
            [2., 59.],
            [3., 68.],
            -12.,
            [1730., 42.],
            [2., 32.],
        ),
        r(
            "Serrated Clock",
            [7., 58.],
            [0., 40.],
            7.,
            [6700., 26.],
            [3., 45.],
        ),
        r(
            "Pilot Sequence",
            [1., 41.],
            [6., 20.],
            12.,
            [2600., 16.],
            [0., 0.],
        ),
        r(
            "Steam Trigger",
            [4., 73.],
            [2., 19.],
            -12.,
            [4100., 28.],
            [1., 27.],
        ),
        r(
            "Glass Conveyor",
            [3., 12.],
            [5., 53.],
            19.,
            [7300., 13.],
            [2., 14.],
        ),
        r(
            "Air Scanner",
            [6., 69.],
            [4., 23.],
            7.,
            [5600., 38.],
            [0., 0.],
        ),
        r(
            "Signal Tides",
            [0., 77.],
            [7., 65.],
            0.,
            [2800., 31.],
            [3., 33.],
        ),
    ],
    [
        r(
            "Dust Aperture",
            [4., 89.],
            [7., 37.],
            12.,
            [4900., 39.],
            [1., 45.],
        ),
        r(
            "Distant Machinery",
            [3., 73.],
            [0., 19.],
            -12.,
            [1570., 27.],
            [2., 34.],
        ),
        r(
            "Hologram Voices",
            [2., 77.],
            [5., 39.],
            7.,
            [3750., 29.],
            [0., 0.],
        ),
        r(
            "Chilled Contact",
            [7., 52.],
            [6., 63.],
            19.,
            [9300., 13.],
            [3., 54.],
        ),
        r(
            "Rusted Vents",
            [6., 52.],
            [1., 45.],
            -12.,
            [2650., 49.],
            [1., 28.],
        ),
        r(
            "Moon Static",
            [0., 5.],
            [4., 67.],
            12.,
            [6300., 20.],
            [3., 63.],
        ),
        r(
            "Silicon Bloom",
            [5., 41.],
            [3., 49.],
            7.,
            [2200., 21.],
            [2., 18.],
        ),
        r(
            "Polar Bore",
            [1., 85.],
            [2., 28.],
            0.,
            [3300., 49.],
            [1., 37.],
        ),
    ],
    [
        r(
            "Arc Impact",
            [0., 38.],
            [3., 59.],
            -12.,
            [4230., 30.],
            [2., 32.],
        ),
        r(
            "Descent Alarm",
            [7., 16.],
            [2., 79.],
            12.,
            [5600., 35.],
            [1., 21.],
        ),
        r(
            "Particle Burst",
            [4., 83.],
            [7., 66.],
            19.,
            [9000., 18.],
            [3., 55.],
        ),
        r(
            "Radar Scatter",
            [3., 24.],
            [0., 14.],
            12.,
            [5700., 22.],
            [3., 27.],
        ),
        r(
            "Breathing Alloy",
            [2., 58.],
            [6., 75.],
            7.,
            [1700., 49.],
            [2., 29.],
        ),
        r(
            "Magnet Kick",
            [0., 5.],
            [1., 11.],
            -12.,
            [1550., 8.],
            [0., 0.],
        ),
        r(
            "Paper Cyberhit",
            [6., 30.],
            [4., 84.],
            0.,
            [3800., 39.],
            [1., 34.],
        ),
        r(
            "Black Satellite",
            [5., 73.],
            [7., 81.],
            -12.,
            [2100., 31.],
            [2., 44.],
        ),
    ],
];

pub(crate) struct Preset {
    pub name: &'static str,
    pub category: usize,
    pub editions: [Patch; EDITIONS.len()],
}

pub(crate) const COUNT: usize = 256;
pub(crate) const LEGACY_COUNT: usize = RECIPES.len() * RECIPES[0].len() * EDITIONS.len();
pub(crate) const SELECTORS: [P; 3] = [P::Program, P::Preset, P::Edition];

pub(crate) fn factory() -> &'static [Preset] {
    static BANK: OnceLock<Vec<Preset>> = OnceLock::new();
    BANK.get_or_init(|| {
        let mut bank = Vec::with_capacity(COUNT);
        for preset in legacy_bank() {
            let mut patch = preset.editions[0];
            patch.legacy_delay = false;
            collection::polish(&mut patch, preset.category);
            bank.push(with_editions(
                preset.name,
                preset.category,
                patch,
                bank.len(),
            ));
        }
        for (category, sketches) in collection::SKETCHES.iter().enumerate() {
            for sketch in sketches {
                bank.push(with_editions(
                    sketch.name,
                    category,
                    collection::voice(sketch, category),
                    bank.len(),
                ));
            }
        }
        assert_eq!(bank.len(), COUNT);
        bank
    })
}

fn legacy_bank() -> &'static [Preset] {
    static LEGACY: OnceLock<Vec<Preset>> = OnceLock::new();
    LEGACY.get_or_init(|| {
        let mut bank = Vec::with_capacity(LEGACY_COUNT / EDITIONS.len());
        for (category, recipes) in RECIPES.iter().enumerate() {
            for (index, recipe) in recipes.iter().enumerate() {
                let preset = bank.len();
                let editions = std::array::from_fn(|edition| {
                    let mut patch = design(recipe, category, index);
                    patch.legacy_delay = true;
                    match edition {
                        1 => {
                            patch.set(P::Cutoff, patch.get(P::Cutoff) * 0.61);
                            patch.set(P::MorphA, patch.get(P::MorphA) * 0.58);
                            patch.set(P::Release, patch.get(P::Release) * 0.64);
                            patch.set(P::LevelB, patch.get(P::LevelB) * 0.73);
                        }
                        2 => {
                            patch.set(P::Unison, (patch.get(P::Unison) + 2.0).min(7.0));
                            patch.set(P::Width, 83.0 + index as f32 * 2.1);
                            patch.set(P::Detune, patch.get(P::Detune) + 8.5 + index as f32);
                            patch.set(P::Chorus, patch.get(P::Chorus) + 14.0);
                            patch.set(P::Space, patch.get(P::Space) + 9.0);
                        }
                        3 => {
                            patch.set(P::Src2, 3.0);
                            patch.set(P::Dst2, 2.0);
                            patch.set(P::Mod2, 42.0 + index as f32 * 4.0);
                            patch.set(P::Lfo2Rate, 0.29 + index as f32 * 0.19);
                            patch.set(P::Lfo2Shape, (index % 4) as f32);
                            patch.set(P::MorphB, (patch.get(P::MorphB) + 37.0) % 100.0);
                            patch.set(P::Delay, patch.get(P::Delay) + 12.0);
                        }
                        _ => {}
                    }
                    patch.set(P::Program, (preset * EDITIONS.len() + edition) as f32);
                    patch.set(P::Preset, preset as f32);
                    patch.set(P::Edition, edition as f32);
                    patch
                });
                bank.push(Preset {
                    name: recipe.name,
                    category,
                    editions,
                });
            }
        }
        bank
    })
}

pub(crate) fn legacy_name(program: usize) -> String {
    let preset = &legacy_bank()[program / EDITIONS.len()];
    let edition = program % EDITIONS.len();
    if edition == 0 {
        preset.name.to_owned()
    } else {
        format!("{} · {}", preset.name, EDITIONS[edition])
    }
}

pub(crate) fn add_legacy_selection(patch: &mut Patch) {
    let program = patch.get(P::Program) as usize;
    patch.set(P::Preset, (program / EDITIONS.len()) as f32);
    patch.set(P::Edition, (program % EDITIONS.len()) as f32);
}

pub(crate) fn is_selection(id: usize) -> bool {
    SELECTORS.iter().any(|param| *param as usize == id)
}

pub(crate) fn set_parameter(patch: &mut Patch, id: usize, value: f32) -> bool {
    let Some(parameter) = PARAMS.get(id).filter(|_| value.is_finite()) else {
        return false;
    };
    if !is_selection(id) {
        return patch.set_normalized(id, value);
    }
    let selection = parameter.plain(value) as usize;
    if parameter.plain(patch.values[id]) as usize == selection {
        return true;
    }
    let mut next = if id == P::Program as usize {
        legacy_bank()[selection / EDITIONS.len()].editions[selection % EDITIONS.len()]
    } else if id == P::Preset as usize {
        factory()[selection].editions[0]
    } else {
        factory()[patch.get(P::Preset) as usize].editions[selection]
    };
    if id != P::Program as usize {
        next.values[P::Program as usize] = patch.values[P::Program as usize];
    }
    for parameter in [P::Bend, P::Wheel, P::Pedal] {
        next.values[parameter as usize] = patch.values[parameter as usize];
    }
    *patch = next;
    true
}

fn with_editions(name: &'static str, category: usize, patch: Patch, index: usize) -> Preset {
    let patch = performance::design(patch, category, index);
    let editions = std::array::from_fn(|edition| {
        let mut patch = patch;
        let get = |p| patch.get(p);
        match edition {
            1 => {
                let values = [
                    (P::Air, get(P::Air) - 3.5),
                    (P::MorphC, get(P::MorphC) * 0.45),
                    (P::Cutoff, get(P::Cutoff) * 0.60),
                    (P::ToneCenter, get(P::ToneCenter) * 0.79),
                    (P::MorphA, get(P::MorphA) * 0.76),
                    (P::LevelB, get(P::LevelB) * 0.81),
                    (P::FilterEnvelope, get(P::FilterEnvelope) * 0.72),
                    (P::ReverbDamping, get(P::ReverbDamping).max(58.0)),
                ];
                patch.set_many(&values);
            }
            2 => {
                let values = [
                    (
                        P::SplitC,
                        if category == 0 {
                            get(P::SplitC)
                        } else {
                            get(P::SplitC) + 9.
                        },
                    ),
                    (P::Unison, (get(P::Unison) + 2.0).max(3.0)),
                    (P::Detune, (get(P::Detune) + 8.0).max(14.0)),
                    (P::Width, get(P::Width).max(88.0)),
                    (P::StereoWidth, (get(P::StereoWidth) + 28.0).max(125.0)),
                    (
                        P::BassMono,
                        get(P::BassMono).max(if category == 0 { 155.0 } else { 90.0 }),
                    ),
                    (P::Chorus, get(P::Chorus) + 12.0),
                    (P::ReverbDiffusion, get(P::ReverbDiffusion) + 17.0),
                    (P::Space, get(P::Space) + 8.0),
                    (P::Output, get(P::Output) - 1.2),
                ];
                patch.set_many(&values);
            }
            3 => {
                let depth = if category == 0 { 22.0 } else { 43.0 };
                let values = [
                    (P::Lfo2Clock, if category == 5 { 2.0 } else { 0.0 }),
                    (P::Lfo2Shape, if category >= 5 { 1.0 } else { 0.0 }),
                    (P::Lfo2Rate, get(P::Lfo2Rate) * 1.69 + 0.12),
                    (P::Src5, 5.),
                    (P::Mod5, if get(P::MorphC) > 50. { -55. } else { 55. }),
                    (P::Src4, 3.0),
                    (P::Dst4, if get(P::LevelB) > 18.0 { 2.0 } else { 1.0 }),
                    (P::Mod4, depth),
                    (P::MorphB, 13.0 + get(P::MorphB) * 0.69),
                    (
                        P::Delay,
                        get(P::Delay) + if category == 0 { 4.0 } else { 12.0 },
                    ),
                    (P::Feedback, (get(P::Feedback) + 6.0).min(56.0)),
                ];
                patch.set_many(&values);
            }
            _ => {}
        }
        patch.set(P::Preset, index as f32);
        patch.set(P::Edition, edition as f32);
        patch.set(P::Program, 0.0);
        patch
    });
    Preset {
        name,
        category,
        editions,
    }
}

fn design(recipe: &Recipe, category: usize, index: usize) -> Patch {
    let mut patch = Patch::defaults();
    let i = index as f32;
    let sound = [
        // attack, decay, sustain, release, sub, width, space, chorus, delay
        [3., 370., 75., 137., 37., 36., 3., 4., 0.],
        [9., 510., 78., 275., 14., 75., 15., 9., 16.],
        [4., 980., 43., 580., 11., 54., 15., 8., 5.],
        [2., 310., 3., 330., 8., 53., 19., 5., 15.],
        [510., 1800., 89., 1850., 11., 92., 34., 21., 10.],
        [8., 470., 72., 350., 19., 76., 14., 8., 16.],
        [385., 2300., 76., 2400., 10., 88., 40., 20., 19.],
        [3., 540., 12., 840., 20., 73., 27., 5., 11.],
    ][category];
    for (param, value) in [
        (P::TableA, recipe.tables[0]),
        (P::TableB, recipe.tables[1]),
        (P::MorphA, recipe.morph[0]),
        (P::MorphB, recipe.morph[1]),
        (P::SemiB, recipe.interval),
        (P::FineB, -8.0 + i * 2.4),
        (P::LevelA, 83.0 - (index % 4) as f32 * 4.0),
        (P::LevelB, 23.0 + (index % 5) as f32 * 9.0),
        (P::Cutoff, recipe.cutoff),
        (P::Resonance, recipe.resonance),
        (P::Warp, recipe.warp[0]),
        (P::WarpAmount, recipe.warp[1]),
        (P::Attack, sound[0] * (1.0 + i * 0.11)),
        (P::Decay, sound[1] * (0.62 + i * 0.14)),
        (P::Sustain, (sound[2] + (i - 3.0) * 2.2).clamp(2.0, 98.0)),
        (P::Release, sound[3] * (0.72 + i * 0.10)),
        (P::Sub, sound[4] + i * 0.8),
        (P::Width, sound[5] + (i - 3.0) * 1.8),
        (P::Space, sound[6] + (i % 3.0) * 2.9),
        (P::Chorus, sound[7]),
        (P::Delay, sound[8] + i * 0.65),
        (
            P::Unison,
            if matches!(category, 4 | 6) {
                5.0
            } else if matches!(category, 2 | 3) {
                1.0 + (index % 2) as f32 * 2.0
            } else {
                3.0
            },
        ),
        (P::Detune, 5.0 + i * 1.9),
        (P::Room, 23.0 + sound[6] * 0.72 + i * 2.1),
        (
            P::Noise,
            if category >= 6 {
                7.0 + i * 2.6
            } else {
                (i % 3.0) * 1.5
            },
        ),
        (P::DelayTime, (index % 5) as f32),
        (P::ModDecay, sound[1] * (0.42 + i * 0.083)),
        (
            P::ModAttack,
            if matches!(category, 4 | 6) {
                sound[0] * 0.75
            } else {
                2.0
            },
        ),
        (P::ModRelease, sound[3] * 0.72),
        (
            P::ModSustain,
            if category >= 4 {
                31.0 + i * 4.0
            } else {
                12.0 + i * 3.0
            },
        ),
        (
            P::Mod1,
            if category == 7 {
                49.0 + i * 3.0
            } else {
                12.0 + i * 3.3
            },
        ),
        (
            P::Lfo1Rate,
            if matches!(category, 4 | 6) {
                0.083 + i * 0.047
            } else {
                0.45 + i * 0.43
            },
        ),
        (P::Lfo1Shape, (index % 6) as f32),
        (
            P::FilterDrive,
            if matches!(category, 0 | 1) {
                2.0 + i * 0.9
            } else {
                i * 0.4
            },
        ),
    ] {
        patch.set(param, value);
    }
    if category == 5 {
        patch.set(P::Lfo1Clock, 1.0 + (index % 5) as f32);
        patch.set(P::Dst2, if index.is_multiple_of(2) { 6.0 } else { 0.0 });
        patch.set(P::Mod2, if index.is_multiple_of(2) { 69.0 } else { 51.0 });
    }
    if category == 6 && !index.is_multiple_of(3) {
        patch.set(P::Filter, if index % 3 == 1 { 1.0 } else { 3.0 });
    }
    if category == 7 {
        patch.set(P::Dst1, if index.is_multiple_of(2) { 4.0 } else { 0.0 });
        if index == 5 {
            patch.set(P::SemiA, -12.0);
            patch.set(P::Dst1, 4.0);
            patch.set(P::Mod1, 100.0);
            patch.set(P::ModDecay, 32.0);
            patch.set(P::Decay, 220.0);
        }
    }
    patch
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn all_factory_patches_are_distinct_and_start_in_range() {
        let bank = factory();
        assert_eq!(bank.len(), COUNT);
        assert_eq!(
            bank.iter().map(|p| p.name).collect::<HashSet<_>>().len(),
            COUNT
        );
        assert_eq!(
            bank.iter()
                .map(|p| {
                    let mut patch = p.editions[0];
                    patch.set(P::Preset, 0.0);
                    patch.values[1..]
                        .iter()
                        .map(|value| value.to_bits())
                        .collect::<Vec<_>>()
                })
                .collect::<HashSet<_>>()
                .len(),
            COUNT
        );
        assert!(
            bank.iter()
                .flat_map(|p| &p.editions)
                .all(|patch| patch.values.iter().all(|v| (0.0..=1.0).contains(v)))
        );
    }
}
