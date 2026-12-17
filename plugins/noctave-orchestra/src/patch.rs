pub use crate::contract::P;
use crate::{
    contract::{LEGACY, Legacy, PROGRAMS},
    gallery,
    parameter::Parameter,
    percussion, scenes, strings, voices, winds,
};
pub const PARTS: [P; 5] = [P::DeskI, P::DeskII, P::DeskIII, P::DeskIV, P::DeskV];
pub const EDITABLE_END: usize = P::Bend as usize;
pub const PARAMS: [Parameter; P::Count as usize] = [
    Parameter::program(PROGRAMS),                               // Program
    strings::patch::PARAMS[strings::patch::P::Output as usize], // Output
    named(
        "Dynamics",
        strings::patch::PARAMS[strings::patch::P::Dynamics as usize],
    ), // Dynamics
    strings::patch::PARAMS[strings::patch::P::Attack as usize], // Attack
    strings::patch::PARAMS[strings::patch::P::Release as usize], // Release
    named(
        "Hall Mix",
        strings::patch::PARAMS[strings::patch::P::Room as usize],
    ), // Room
    strings::patch::PARAMS[strings::patch::P::Tone as usize],   // Tone
    strings::patch::PARAMS[strings::patch::P::Width as usize],  // Width
    strings::patch::PARAMS[strings::patch::P::Hold as usize],   // Hold
    strings::patch::PARAMS[strings::patch::P::Decay as usize],  // Decay
    strings::patch::PARAMS[strings::patch::P::Echo as usize],   // Echo
    strings::patch::PARAMS[strings::patch::P::Time as usize],   // Time
    strings::patch::PARAMS[strings::patch::P::Legato as usize], // Legato
    strings::patch::PARAMS[strings::patch::P::Vibrato as usize], // Vibrato
    strings::patch::PARAMS[strings::patch::P::BendRange as usize], // BendRange
    strings::patch::PARAMS[strings::patch::P::Section as usize], // Section
    named(
        "Bowing",
        strings::patch::PARAMS[strings::patch::P::Articulation as usize],
    ), // StringArt
    named(
        "String Mode",
        strings::patch::PARAMS[strings::patch::P::Mode as usize],
    ), // StringMode
    winds::patch::PARAMS[winds::patch::P::InstrumentA as usize], // InstrumentA
    winds::patch::PARAMS[winds::patch::P::InstrumentB as usize], // InstrumentB
    winds::patch::PARAMS[winds::patch::P::Blend as usize],      // Blend
    winds::patch::PARAMS[winds::patch::P::Interval as usize],   // Interval
    named(
        "Wind Articulation",
        winds::patch::PARAMS[winds::patch::P::Articulation as usize],
    ), // WindArt
    named(
        "Wind Mode",
        winds::patch::PARAMS[winds::patch::P::Mode as usize],
    ), // WindMode
    winds::patch::PARAMS[winds::patch::P::Range as usize],      // Range
    named(
        "Singer",
        voices::patch::PARAMS[voices::patch::P::Group as usize],
    ), // Group
    voices::patch::PARAMS[voices::patch::P::A as usize],        // A
    voices::patch::PARAMS[voices::patch::P::B as usize],        // B
    voices::patch::PARAMS[voices::patch::P::Morph as usize],    // Morph
    named(
        "Vocal Mode",
        voices::patch::PARAMS[voices::patch::P::Mode as usize],
    ), // VoiceMode
    named(
        "Vocal Attack",
        voices::patch::PARAMS[voices::patch::P::Attack as usize],
    ), // VoiceAttack
    named(
        "Vocal Vibrato",
        voices::patch::PARAMS[voices::patch::P::Vibrato as usize],
    ), // VoiceVibrato
    named(
        "Vocal Legato",
        voices::patch::PARAMS[voices::patch::P::Transition as usize],
    ), // VoiceTransition
    percussion::patch::PARAMS[percussion::patch::P::Layout as usize], // Layout
    percussion::patch::PARAMS[percussion::patch::P::SoundA as usize], // SoundA
    percussion::patch::PARAMS[percussion::patch::P::SoundB as usize], // SoundB
    named(
        "Strike",
        percussion::patch::PARAMS[percussion::patch::P::Articulation as usize],
    ), // PercussionArt
    percussion::patch::PARAMS[percussion::patch::P::Tail as usize], // Tail
    percussion::patch::PARAMS[percussion::patch::P::Tune as usize], // Tune
    percussion::patch::PARAMS[percussion::patch::P::Damping as usize], // Damping
    percussion::patch::PARAMS[percussion::patch::P::Rate as usize], // Rate
    percussion::patch::PARAMS[percussion::patch::P::Rise as usize], // Rise
    Parameter::discrete("Ensemble Part 1", &["Off", "On"]),
    Parameter::discrete("Ensemble Part 2", &["Off", "On"]),
    Parameter::discrete("Ensemble Part 3", &["Off", "On"]),
    Parameter::discrete("Ensemble Part 4", &["Off", "On"]),
    Parameter::discrete("Ensemble Part 5", &["Off", "On"]),
    strings::patch::PARAMS[strings::patch::P::Bend as usize], // Bend
    strings::patch::PARAMS[strings::patch::P::Wheel as usize], // Wheel
    winds::patch::PARAMS[winds::patch::P::Expression as usize], // Expression
    strings::patch::PARAMS[strings::patch::P::Pedal as usize], // Pedal
];
const fn named(name: &'static str, mut param: Parameter) -> Parameter {
    param.name = name;
    param
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Ensemble,
    Strings,
    Woodwinds,
    Brass,
    Voices,
    Percussion,
    Harp,
    Keys,
    Mallets,
}

#[derive(Clone, Copy)]
pub struct Preset {
    pub name: &'static str,
    pub category: &'static str,
    pub family: Family,
}

pub const GALLERY_START: usize = 408;

const fn catalog() -> [Preset; PROGRAMS] {
    let mut presets = [Preset {
        name: "",
        category: "",
        family: Family::Ensemble,
    }; PROGRAMS];
    let mut idx = 0;
    while idx < scenes::SCORES.len() {
        let score = &scenes::SCORES[idx];
        presets[idx] = Preset {
            name: score.name,
            category: score.group,
            family: Family::Ensemble,
        };
        idx += 1;
    }
    macro_rules! section {
        ($family:ident,$index:literal,$preset:ident,$kind:expr) => {{
            assert!(idx == LEGACY[$index].first);
            assert!($family::patch::PRESETS.len() == LEGACY[$index].count);
            assert!($family::patch::PARAMS.len() == LEGACY[$index].ids.len());
            assert!($family::patch::EDITABLE_END == LEGACY[$index].saved);
            let mut i = 0;
            while i < $family::patch::PRESETS.len() {
                let $preset = &$family::patch::PRESETS[i];
                presets[idx] = Preset {
                    name: $preset.name,
                    category: $preset.category,
                    family: $kind,
                };
                i += 1;
                idx += 1;
            }
        }};
    }
    section!(strings, 0, p, Family::Strings);
    section!(
        winds,
        1,
        p,
        if p.brass() {
            Family::Brass
        } else {
            Family::Woodwinds
        }
    );
    section!(voices, 2, p, Family::Voices);
    section!(percussion, 3, p, Family::Percussion);
    assert!(idx == GALLERY_START);
    let mut i = 0;
    while i < gallery::PROGRAMS.len() {
        let program = &gallery::PROGRAMS[i];
        presets[idx] = Preset {
            name: program.name,
            category: program.category,
            family: program.family,
        };
        i += 1;
        idx += 1;
    }
    assert!(idx == PROGRAMS);
    presets
}

pub static PRESETS: [Preset; PROGRAMS] = catalog();

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Patch(pub [f32; PARAMS.len()]);

impl Patch {
    pub fn from_program(index: usize) -> Self {
        let index = index.min(PROGRAMS - 1);
        let mut p = Self([0.; PARAMS.len()]);
        p.set(P::Program, index as f32);
        p.0[P::Bend as usize] = winds::patch::BEND_CENTER;
        p.0[P::Expression as usize] = 1.;
        for id in PARTS {
            p.set(id, 1.);
        }
        p.set(P::Output, -8.);
        p.set(P::BendRange, 2.);
        p.set(P::Tone, 0.);
        p.set(P::Width, 100.);
        p.set(P::Time, 360.);
        p.set(P::Dynamics, 55.);
        p.set(P::Legato, 45.);
        match index {
            0..32 => scenes::SCORES[index].apply(&mut p),
            32..112 => p.import(
                &LEGACY[0],
                &strings::patch::Patch::from_program(index - 32).0,
            ),
            112..219 => p.import(
                &LEGACY[1],
                &winds::patch::Patch::from_program(index - 112).0,
            ),
            219..299 => p.import(
                &LEGACY[2],
                &voices::patch::Patch::from_program(index - 219).0,
            ),
            299..408 => p.import(
                &LEGACY[3],
                &percussion::patch::Patch::from_program(index - 299).0,
            ),
            _ => gallery::PROGRAMS[index - GALLERY_START].apply(&mut p),
        };
        p
    }

    fn import(&mut self, desc: &Legacy, src: &[f32]) {
        for (&id, &value) in desc.ids.iter().zip(src).skip(1) {
            self.0[id as usize] = value;
        }
    }

    pub fn project<const N: usize>(self, section: usize) -> [f32; N] {
        let desc = &LEGACY[section];
        let mut values = std::array::from_fn(|i| self.unit(desc.ids[i]));
        values[0] = (self.program() - desc.first) as f32 / (desc.count - 1) as f32;
        values
    }
    pub fn program(self) -> usize {
        self.plain(P::Program) as usize
    }
    pub fn unit(self, id: P) -> f32 {
        self.0[id as usize]
    }
    pub fn plain(self, id: P) -> f32 {
        PARAMS[id as usize].plain(self.unit(id))
    }
    pub fn set(&mut self, id: P, value: f32) {
        self.0[id as usize] = PARAMS[id as usize].normalized(value);
    }
    pub fn apply(&mut self, id: usize, value: f32) -> bool {
        let Some(param) = PARAMS.get(id).filter(|_| value.is_finite()) else {
            return false;
        };
        if id == P::Program as usize {
            let mut next = Self::from_program(param.plain(value) as usize);
            next.0[EDITABLE_END..].copy_from_slice(&self.0[EDITABLE_END..]);
            *self = next;
        } else {
            self.0[id] = value.clamp(0., 1.);
        }
        true
    }
}
