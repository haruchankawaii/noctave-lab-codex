use crate::parameter::Parameter;

const ARTICULATIONS: &[&str] = &[
    "Fingerstyle",
    "Pick",
    "Slap",
    "Pop",
    "Muted",
    "Ghost",
    "Slap & Pop",
];
const TUNINGS: &[&str] = &["B Standard", "Drop A", "Drop G", "Drop F#", "Drop E"];
const AMPS: &[&str] = &["Direct DI", "Studio", "Tube", "High Gain", "Fuzz"];
const LEGATO: &[&str] = &["Off", "Slide"];

pub const OPEN: [i16; 5] = [23, 28, 33, 38, 43];
pub const OPEN_TUNINGS: [[i16; 5]; 5] = [
    OPEN,
    [21, 28, 33, 38, 43],
    [19, 26, 31, 36, 41],
    [18, 25, 30, 35, 40],
    [16, 23, 28, 33, 38],
];
pub const BEND_CENTER: f32 = 8192.0 / 16383.0;

macro_rules! parameters {
    ($($id:ident: $parameter:expr);+ $(;)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[repr(usize)]
        pub enum P { $($id,)+ Count }
        pub const PARAMS: [Parameter; P::Count as usize] = [$($parameter),+];
    };
}

parameters! {
    Program: Parameter::program(PRESETS.len());
    Output: Parameter::continuous("Output", "dB", -30.0, 8.0);
    Articulation: Parameter::discrete("Articulation", ARTICULATIONS);
    Tuning: Parameter::discrete("Tuning", TUNINGS);
    Legato: Parameter::discrete("Legato", LEGATO);
    Amp: Parameter::discrete("Amp", AMPS);
    Drive: Parameter::continuous("Drive", "%", 0.0, 100.0);
    Blend: Parameter::continuous("Amp Blend", "%", 0.0, 100.0);
    Tone: Parameter::continuous("Tone", "%", -100.0, 100.0);
    Body: Parameter::continuous("Low Body", "dB", -6.0, 8.0);
    Impact: Parameter::continuous("Sub Impact", "%", 0.0, 100.0);
    Attack: Parameter::continuous("Attack", "ms", 0.25, 160.0);
    Decay: Parameter::continuous("Decay", "ms", 20.0, 3_000.0);
    Sustain: Parameter::continuous("Sustain Level", "%", 0.0, 100.0);
    Release: Parameter::continuous("Release", "ms", 12.0, 4_000.0);
    Hold: Parameter::continuous("Sustain Hold", "ms", 0.0, 6_000.0);
    BendRange: Parameter::continuous("Bend Range", "st", 1.0, 12.0);
    Bend: Parameter::continuous("Pitch Bend", "%", -100.0, 100.0);
    Wheel: Parameter::continuous("Mod Wheel", "%", 0.0, 100.0);
    Pedal: Parameter::continuous("Sustain Pedal", "%", 0.0, 100.0);
}

pub const EDITABLE_END: usize = P::Bend as usize;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Patch(pub [f32; PARAMS.len()]);

impl Patch {
    pub fn from_program(index: usize) -> Self {
        let index = index.min(PRESETS.len() - 1);
        let mut patch = [0.0; PARAMS.len()];
        patch[P::Program as usize] = PARAMS[0].normalized(index as f32);
        patch[P::Bend as usize] = BEND_CENTER;
        for (id, plain) in (1..EDITABLE_END).zip(PRESETS[index].values) {
            patch[id] = PARAMS[id].normalized(plain);
        }
        Self(patch)
    }

    pub fn unit(self, id: P) -> f32 {
        self.0[id as usize]
    }

    pub fn plain(self, id: P) -> f32 {
        PARAMS[id as usize].plain(self.unit(id))
    }

    pub fn apply(&mut self, id: usize, value: f32) -> bool {
        let Some(parameter) = PARAMS.get(id).filter(|_| value.is_finite()) else {
            return false;
        };
        let value = value.clamp(0.0, 1.0);
        if id == P::Program as usize {
            let mut next = Self::from_program(parameter.plain(value) as usize);
            next.0[EDITABLE_END..].copy_from_slice(&self.0[EDITABLE_END..]);
            *self = next;
        } else {
            self.0[id] = value;
        }
        true
    }
}

pub struct Preset {
    pub name: &'static str,
    pub category: &'static str,
    values: [f32; EDITABLE_END - 1],
}

const fn preset(
    name: &'static str,
    category: &'static str,
    values: [f32; EDITABLE_END - 1],
) -> Preset {
    Preset {
        name,
        category,
        values,
    }
}

#[rustfmt::skip]
pub const PRESETS: [Preset; 30] = [
    //                            dB  art tune gl  amp  drv mix  tone body hit   A    D     S    R    hold  bend
    preset("Studio Finger",       "Finger", [-5., 0., 0., 0., 1.,  9., 36.,   0.,  1.,  0., 0.8,  750., 86.,  130.,    0., 2.]),
    preset("Finger Direct",       "Finger", [-3., 0., 0., 0., 0.,  0.,  0.,   0.,  0.,  0., 0.4, 1100., 94.,  122.,    0., 2.]),
    preset("Round Finger",        "Finger", [-6., 0., 0., 0., 2., 15., 35., -47.,  3.,  0., 1.8,  980., 87.,  185.,    0., 2.]),
    preset("Deep Pocket",         "Finger", [-6., 0., 1., 0., 1., 24., 54., -57.,  4.,  0., 1.7,  330., 66.,   82.,    0., 2.]),
    preset("Slow Finger Bloom",   "Finger", [-5., 0., 0., 1., 1.,  6., 26., -23.,  1.,  0., 44., 1400., 93., 1200.,  220., 3.]),
    preset("Bridge Pick DI",      "Pick",   [-4., 1., 0., 0., 0.,  0.,  0.,   0.,  0.,  0., 0.3,  860., 91.,  115.,    0., 2.]),
    preset("Studio Pick",         "Pick",   [-6., 1., 0., 0., 1., 13., 47.,  12.,  1.,  0., 0.4,  580., 78.,   95.,    0., 2.]),
    preset("Chorus-Ready Pick",   "Pick",   [-6., 1., 0., 0., 1., 10., 31.,  34., -1.,  0., 1.2, 1250., 84.,  460.,    0., 2.]),
    preset("Tube Pick",           "Pick",   [-7., 1., 0., 0., 2., 37., 68., -17.,  2.,  0., 0.7,  660., 77.,  134.,    0., 2.]),
    preset("Tight Mute",          "Muted",  [-4., 4., 0., 0., 1., 23., 41.,   4.,  2.,  0., 0.4,  130., 41.,   55.,    0., 2.]),
    preset("Short Ghost",         "Muted",  [-6., 5., 0., 0., 2., 16., 58.,  18., -1.,  0., 0.4,   65., 10.,   32.,    0., 2.]),
    preset("Muted Doom",          "Muted",  [-8., 4., 1., 0., 4., 64., 72., -34.,  5.,  8., 0.9,  210., 47.,  133.,    0., 2.]),
    preset("Thumb Slap",          "Slap",   [-6., 2., 0., 0., 1.,  7., 40.,  21.,  1.,  0., 0.4,  510., 69.,   96.,    0., 2.]),
    preset("Slap and Pop",        "Slap",   [-7., 6., 0., 0., 1., 20., 55.,  43.,  2.,  0., 0.3,  340., 68.,   83.,    0., 2.]),
    preset("Bright Pop",         "Slap",   [-8., 3., 0., 0., 1.,  8., 47.,  54., -1.,  0., 0.3,  300., 70.,   75.,    0., 2.]),
    preset("Dirty Slap",          "Slap",   [-9., 2., 0., 0., 2., 53., 62.,  33.,  2.,  0., 0.4,  454., 76.,  114.,    0., 2.]),
    preset("Djent Drop A",        "Metal",  [-6., 1., 1., 0., 3., 66., 74.,  28.,  6.,  0., 0.3,  242., 78.,   51.,    0., 2.]),
    preset("Drop G Grind",        "Metal",  [-6., 1., 2., 0., 3., 77., 78.,  18.,  6.,  6., 0.4,  290., 72.,   76.,    0., 2.]),
    preset("Thall Drop F#",       "Metal",  [-6., 1., 3., 0., 3., 84., 76.,  -7.,  7., 12., 0.5,  295., 70.,  116.,    0., 3.]),
    preset("Thall Drop E",        "Metal",  [-6., 1., 4., 1., 3., 91., 73.,  -2.,  7.,  9., 0.5,  375., 73.,  129.,    0., 4.]),
    preset("Dry Fret Grind",      "Metal",  [-8., 1., 2., 0., 3., 75., 92.,  60.,  1.,  0., 0.3,  197., 70.,   45.,    0., 2.]),
    preset("Open Doom",           "Metal",  [-9., 0., 1., 0., 4., 75., 81., -42.,  5.,  0., 1.0, 1050., 90.,  565.,  350., 2.]),
    preset("Damped Drop G",       "Metal",  [-6., 4., 2., 0., 3., 64., 79.,  25.,  4.,  5., 0.3,  105., 42.,   52.,    0., 2.]),
    preset("Sub Detonation",      "Impact", [-9., 1., 3., 0., 3., 72., 55.,   6.,  5., 97., 0.4,  390., 39.,  470.,   50., 7.]),
    preset("Drop E Impact",       "Impact", [-9., 1., 4., 0., 4., 59., 65.,  -9.,  6., 86., 0.3,  490., 24.,  370.,    0., 7.]),
    preset("Low Pulse",           "Impact", [-8., 0., 1., 0., 1., 12., 23., -55.,  4., 62., 0.4,  208., 25.,  285.,    0., 2.]),
    preset("Rising Pressure",     "Ambient",[-7., 0., 2., 1., 2., 26., 48., -33.,  5.,  0., 83., 1620., 94., 1320.,  400., 4.]),
    preset("Held Ground",         "Ambient",[-8., 0., 3., 0., 1., 12., 30., -44.,  4.,  0., 34., 2520., 94., 2485.,  960., 2.]),
    preset("Under the Swell",     "Ambient",[-7., 1., 0., 1., 2., 22., 53., -16.,  2.,  0., 66., 1860., 85., 1605.,  440., 3.]),
    preset("Slow Fuzz Drone",     "Ambient",[-9., 0., 1., 1., 4., 68., 75., -28.,  5.,  0., 112.,2100., 91., 2650., 1220., 5.]),
];
