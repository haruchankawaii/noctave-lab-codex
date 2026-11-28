use crate::parameter::Parameter;

pub const BEND_CENTER: f32 = 8192.0 / 16383.0;
pub const SOURCE_COUNT: usize = 53;

macro_rules! choices {
    ($name:ident, $($id:ident => $label:literal),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[repr(usize)]
        pub enum $name { $($id),+ }

        impl $name {
            pub const LABELS: &'static [&'static str] = &[$($label),+];
            const VALUES: &'static [Self] = &[$(Self::$id),+];

            pub fn from_index(index: usize) -> Self {
                Self::VALUES[index.min(Self::VALUES.len() - 1)]
            }
        }
    };
}

choices!(Group,
    Baritone => "Baritone",
    Tenor => "Air Tenor",
    Mezzo => "Mezzo",
    Soprano => "Air Soprano",
    Low => "Low Choir",
    High => "High Choir",
    Mixed => "Mixed Choir",
    Breath => "Breath Choir",
    Chapel => "Chapel Choir",
    Deep => "Deep Solo",
    Inhale => "Vocal Air FX",
);

choices!(Vowel, Ah => "Ah", Eh => "Eh", Ee => "Ee", Oh => "Oh", Oo => "Oo");
choices!(Mode, Poly => "Polyphonic", Legato => "Solo Legato", Short => "Short", Reverse => "Reverse");

impl Group {
    pub fn source(self, vowel: Vowel, mode: Mode) -> usize {
        let id = vowel as usize + 1;
        match self {
            Self::Chapel if vowel == Vowel::Ah => 41,
            Self::Chapel => Self::Mixed as usize * 5 + id,
            Self::Deep if vowel == Vowel::Ah => {
                if mode == Mode::Short {
                    43
                } else {
                    42
                }
            }
            Self::Deep => id,
            Self::Inhale => 52,
            _ => self as usize * 5 + id,
        }
    }

    pub fn transition(self, vowel: Vowel, from: i16, to: i16) -> Option<usize> {
        if self != Self::Deep || vowel != Vowel::Ah {
            return None;
        }
        match to - from {
            step @ -4..=-1 => Some((48 + step) as usize),
            step @ 1..=4 => Some((47 + step) as usize),
            _ => None,
        }
    }
}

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
    Output: Parameter::continuous("Output", "dB", -36.0, 4.0);
    Group: Parameter::discrete("Voice", Group::LABELS);
    A: Parameter::discrete("Vowel A", Vowel::LABELS);
    B: Parameter::discrete("Vowel B", Vowel::LABELS);
    Morph: Parameter::continuous("Vowel Morph", "%", 0.0, 100.0);
    Mode: Parameter::discrete("Playing Mode", Mode::LABELS);
    Attack: Parameter::continuous("Attack", "ms", 0.5, 2_600.0);
    Hold: Parameter::continuous("Sustain Hold", "ms", 0.0, 6_000.0);
    Release: Parameter::continuous("Release", "ms", 12.0, 8_000.0);
    Vibrato: Parameter::continuous("Vibrato Depth", "ct", 0.0, 40.0);
    Tone: Parameter::continuous("Tone", "%", -100.0, 100.0);
    Width: Parameter::continuous("Stereo Width", "%", 0.0, 150.0);
    Room: Parameter::continuous("Reverb Mix", "%", 0.0, 95.0);
    Decay: Parameter::continuous("Reverb Time", "ms", 220.0, 12_000.0);
    Echo: Parameter::continuous("Echo Mix", "%", 0.0, 70.0);
    Delay: Parameter::continuous("Echo Time", "ms", 45.0, 1_100.0);
    Transition: Parameter::continuous("Legato Time", "ms", 12.0, 200.0);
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
        let mut patch = [0.; PARAMS.len()];
        patch[0] = PARAMS[0].normalized(index as f32);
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
        let value = value.clamp(0., 1.);
        if id == P::Program as usize {
            let mut program = Self::from_program(parameter.plain(value) as usize);
            program.0[EDITABLE_END..].copy_from_slice(&self.0[EDITABLE_END..]);
            *self = program;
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

impl Preset {
    const fn new(
        name: &'static str,
        category: &'static str,
        group: Group,
        a: Vowel,
        b: Vowel,
    ) -> Self {
        let mut preset = Self {
            name,
            category,
            values: [0.; EDITABLE_END - 1],
        };
        preset.set(P::Group, group as usize as f32);
        preset.set(P::A, a as usize as f32);
        preset.set(P::B, b as usize as f32);
        preset.set(P::Output, -8.2);
        preset.set(P::BendRange, 2.);
        preset.set(P::Transition, 52.);
        preset
            .amp(22., 0., 590.)
            .color(0., 100., 0.)
            .space(10., 1900., 0., 405.)
    }

    const fn set(&mut self, parameter: P, value: f32) {
        self.values[parameter as usize - 1] = value;
    }

    const fn amp(mut self, attack: f32, hold: f32, release: f32) -> Self {
        self.set(P::Attack, attack);
        self.set(P::Hold, hold);
        self.set(P::Release, release);
        self
    }

    const fn color(mut self, tone: f32, width: f32, vibrato: f32) -> Self {
        self.set(P::Tone, tone);
        self.set(P::Width, width);
        self.set(P::Vibrato, vibrato);
        self
    }

    const fn space(mut self, mix: f32, decay: f32, echo: f32, time: f32) -> Self {
        self.set(P::Room, mix);
        self.set(P::Decay, decay);
        self.set(P::Echo, echo);
        self.set(P::Delay, time);
        self
    }

    const fn morph(mut self, amount: f32) -> Self {
        self.set(P::Morph, amount);
        self
    }

    const fn play(mut self, mode: Mode, ms: f32) -> Self {
        self.set(P::Mode, mode as usize as f32);
        self.set(P::Transition, ms);
        self
    }
}

use Group::*;
use Mode::*;
use Vowel::*;

const SOLO: &str = "Solo";
const CHOIR: &str = "Choir";
const SWELL: &str = "Swell";
const AMBIENT: &str = "Ambient";
const SHORTS: &str = "Short Voices";
const FX: &str = "Reverse & FX";

#[rustfmt::skip]
pub const PRESETS: &[Preset] = &[
    Preset::new("Studio Choir", CHOIR, Mixed, Oo, Ah).morph(22.).amp(55., 0., 790.).space(19., 2940., 0., 405.),
    Preset::new("Airy Solo", SOLO, Soprano, Oo, Ah).color(-16., 88., 2.7).space(17., 2100., 0., 350.).play(Legato, 55.),
    Preset::new("Low Choir", CHOIR, Low, Ah, Oh).color(-15., 107., 0.).space(13., 2390., 0., 405.),
    Preset::new("Cathedral Swell", SWELL, Mixed, Oo, Ah).morph(24.).amp(680., 330., 3350.).color(-21., 141., 1.6).space(57., 9100., 14., 626.),
    Preset::new("Deep Ah Legato", SOLO, Deep, Ah, Ah).amp(21., 0., 530.).color(-4., 82., 1.).space(12., 2070., 0., 402.).play(Legato, 49.),
    Preset::new("Chapel Unison", CHOIR, Chapel, Ah, Ah).amp(30., 0., 720.).color(-10., 116., 0.).space(15., 2720., 0., 405.),
    Preset::new("Baritone Ah", SOLO, Baritone, Ah, Oh).amp(18., 0., 550.),
    Preset::new("Baritone Eh", SOLO, Baritone, Eh, Ah).amp(13., 0., 515.).color(5., 93., 0.),
    Preset::new("Baritone Ee", SOLO, Baritone, Ee, Oh).amp(17., 0., 520.).color(-15., 88., 0.),
    Preset::new("Baritone Oh", SOLO, Baritone, Oh, Ah).amp(22., 0., 610.).color(-12., 94., 0.),
    Preset::new("Baritone Oo", SOLO, Baritone, Oo, Eh).amp(29., 0., 635.).color(-7., 92., 0.),
    Preset::new("Tenor Ah", SOLO, Tenor, Ah, Ee).amp(17., 0., 515.).color(-3., 86., 0.),
    Preset::new("Tenor Eh", SOLO, Tenor, Eh, Oo).amp(16., 0., 505.).color(3., 88., 0.),
    Preset::new("Tenor Ee", SOLO, Tenor, Ee, Ah).amp(16., 0., 535.).color(-12., 90., 0.),
    Preset::new("Tenor Oh", SOLO, Tenor, Oh, Ah).amp(25., 0., 655.).color(-12., 91., 0.),
    Preset::new("Tenor Oo", SOLO, Tenor, Oo, Oh).amp(23., 0., 625.).color(-3., 91., 0.),
    Preset::new("Mezzo Ah", SOLO, Mezzo, Ah, Oo).amp(21., 0., 570.).color(-6., 91., 0.),
    Preset::new("Mezzo Eh", SOLO, Mezzo, Eh, Ah).amp(17., 0., 515.).color(-8., 87., 0.),
    Preset::new("Mezzo Ee", SOLO, Mezzo, Ee, Oh).amp(14., 0., 540.).color(-14., 84., 0.),
    Preset::new("Mezzo Oh", SOLO, Mezzo, Oh, Ah).amp(23., 0., 640.).color(-13., 88., 0.),
    Preset::new("Mezzo Oo", SOLO, Mezzo, Oo, Eh).amp(28., 0., 670.).color(-7., 88., 0.),
    Preset::new("Soprano Ah", SOLO, Soprano, Ah, Oh).amp(16., 0., 555.).color(-10., 97., 0.),
    Preset::new("Soprano Eh", SOLO, Soprano, Eh, Ee).amp(18., 0., 537.).color(-3., 93., 0.),
    Preset::new("Soprano Ee", SOLO, Soprano, Ee, Ah).amp(17., 0., 570.).color(-16., 97., 0.),
    Preset::new("Soprano Oh", SOLO, Soprano, Oh, Oo).amp(29., 0., 655.).color(-11., 97., 0.),
    Preset::new("High Choir Ah", CHOIR, High, Ah, Oo).amp(35., 0., 720.).color(-6., 116., 0.),
    Preset::new("High Choir Eh", CHOIR, High, Eh, Ah).amp(33., 0., 710.).color(-9., 123., 0.),
    Preset::new("High Choir Ee", CHOIR, High, Ee, Oo).amp(35., 0., 775.).color(-23., 119., 0.),
    Preset::new("High Choir Oh", CHOIR, High, Oh, Ah).amp(41., 0., 790.).color(-10., 120., 0.),
    Preset::new("High Choir Oo", CHOIR, High, Oo, Oh).amp(47., 0., 790.).color(-5., 120., 0.),
    Preset::new("Low Choir Eh", CHOIR, Low, Eh, Oh).amp(33., 0., 660.).color(-7., 105., 0.),
    Preset::new("Low Choir Ee", CHOIR, Low, Ee, Ah).amp(37., 0., 685.).color(-21., 104., 0.),
    Preset::new("Low Choir Oh", CHOIR, Low, Oh, Ah).amp(41., 0., 760.).color(-11., 106., 0.),
    Preset::new("Low Choir Oo", CHOIR, Low, Oo, Ah).amp(47., 0., 775.).color(-15., 112., 0.),
    Preset::new("Full Choir Ah", CHOIR, Mixed, Ah, Oh).amp(38., 0., 820.).color(-3., 125., 0.),
    Preset::new("Full Choir Eh", CHOIR, Mixed, Eh, Oo).amp(43., 0., 770.).color(-14., 119., 0.),
    Preset::new("Full Choir Ee", CHOIR, Mixed, Ee, Ah).amp(39., 0., 790.).color(-23., 122., 0.),
    Preset::new("Full Choir Oh", CHOIR, Mixed, Oh, Ah).amp(42., 0., 890.).color(-8., 124., 0.),
    Preset::new("Full Choir Oo", CHOIR, Mixed, Oo, Ah).amp(46., 0., 915.).color(-8., 124., 0.),
    Preset::new("Breath Choir Ah", CHOIR, Breath, Ah, Oh).amp(87., 0., 1050.).color(-22., 128., 1.9),
    Preset::new("Breath Choir Eh", CHOIR, Breath, Eh, Ah).amp(82., 0., 975.).color(-14., 112., 1.2),
    Preset::new("Breath Choir Ee", CHOIR, Breath, Ee, Oo).amp(72., 0., 890.).color(-19., 123., 1.8),
    Preset::new("Breath Choir Oh", CHOIR, Breath, Oh, Ah).amp(97., 0., 1090.).color(-20., 127., 1.4),
    Preset::new("Breath Choir Oo", CHOIR, Breath, Oo, Ah).amp(108., 0., 1100.).color(-26., 127., 2.0),
    Preset::new("Deep Staccato Ah", SHORTS, Deep, Ah, Ah).amp(4.4, 0., 180.).space(10., 1900., 0., 380.).play(Short, 43.),
    Preset::new("High Vocal Pluck", SHORTS, Soprano, Ee, Ah).amp(8., 0., 240.).color(7., 113., 0.).space(22., 2960., 32., 240.).play(Short, 47.),
    Preset::new("Chamber Pulses", SHORTS, Chapel, Ah, Oh).amp(13., 0., 250.).color(-18., 116., 0.).space(20., 2820., 16., 307.).play(Short, 37.),
    Preset::new("Low Choir Stabs", SHORTS, Low, Oh, Ah).amp(9., 0., 210.).color(-24., 112., 0.).space(12., 2180., 18., 221.).play(Short, 43.),
    Preset::new("Paper Syllables", SHORTS, Tenor, Eh, Oo).amp(7., 0., 250.).color(14., 112., 0.).space(17., 2360., 32., 363.).play(Short, 43.),
    Preset::new("Breath Percussion", SHORTS, Inhale, Ah, Ah).amp(1.5, 110., 210.).color(24., 123., 0.).space(23., 2600., 28., 198.),
    Preset::new("Cellar Legato", SOLO, Deep, Ah, Oh).amp(37., 16., 710.).color(-45., 69., 0.8).space(15., 2450., 0., 420.).play(Legato, 65.),
    Preset::new("Wordless Alto", SOLO, Mezzo, Oo, Eh).morph(12.).amp(32., 0., 800.).color(-16., 97., 2.2).space(21., 3290., 11., 485.).play(Legato, 67.),
    Preset::new("Drawn to the Light", SOLO, Tenor, Oh, Ee).amp(46., 50., 1200.).color(-16., 109., 3.8).space(31., 4410., 16., 524.).play(Legato, 82.),
    Preset::new("Upper Register Veil", SOLO, Soprano, Oh, Ah).morph(17.).amp(94., 160., 1620.).color(-29., 128., 4.).space(35., 5360., 16., 589.).play(Legato, 92.),
    Preset::new("Midnight Choir", CHOIR, Low, Oo, Ah).morph(19.).amp(133., 190., 1760.).color(-38., 129., 1.1).space(39., 5710., 10., 483.),
    Preset::new("Antiphon Room", CHOIR, Chapel, Ah, Oh).morph(21.).amp(113., 185., 1660.).color(-22., 128., 1.6).space(41., 5650., 11., 475.),
    Preset::new("Faraway Sopranos", CHOIR, High, Oo, Ah).morph(41.).amp(243., 215., 1890.).color(-30., 143., 2.4).space(41., 6750., 13., 522.),
    Preset::new("Choir Through Glass", CHOIR, Mixed, Ee, Oh).morph(38.).amp(77., 100., 1210.).color(-27., 123., 1.4).space(32., 4540., 24., 314.),
    Preset::new("Palestrina Air", SWELL, Chapel, Ah, Oo).morph(15.).amp(265., 380., 2460.).color(-34., 127., 0.).space(52., 8160., 8., 592.),
    Preset::new("Moonlit Crescendo", SWELL, High, Oo, Ah).morph(8.).amp(580., 430., 2620.).color(-24., 140., 2.1).space(47., 7470., 16., 575.),
    Preset::new("Over the Flood", SWELL, Low, Oh, Ah).morph(13.).amp(465., 450., 2450.).color(-44., 133., 1.7).space(48., 7300., 12., 710.),
    Preset::new("Airing of the Chapel", SWELL, Chapel, Ah, Ee).morph(10.).amp(410., 520., 3470.).color(-27., 143., 2.9).space(58., 9780., 14., 805.),
    Preset::new("Cloudmouth", AMBIENT, Breath, Oo, Oh).morph(35.).amp(750., 610., 4140.).color(-56., 145., 3.1).space(62., 10_100., 20., 872.),
    Preset::new("Faint Humming", AMBIENT, Mezzo, Oo, Oo).amp(300., 330., 1850.).color(-72., 121., 1.3).space(43., 5610., 9., 521.),
    Preset::new("The Last Light", AMBIENT, Mixed, Oh, Oo).morph(44.).amp(495., 625., 3930.).color(-45., 142., 3.0).space(59., 9280., 14., 799.),
    Preset::new("Deep Space Choir", AMBIENT, Low, Oo, Ee).morph(24.).amp(510., 746., 4230.).color(-53., 143., 1.1).space(64., 10_450., 20., 908.),
    Preset::new("Silk Constellation", AMBIENT, High, Eh, Oo).morph(32.).amp(477., 440., 2760.).color(-26., 140., 2.3).space(51., 7810., 27., 620.),
    Preset::new("Distant Sigh", AMBIENT, Soprano, Oh, Ah).morph(15.).amp(230., 490., 2930.).color(-43., 124., 3.9).space(54., 8710., 29., 656.),
    Preset::new("Underwater Chorus", AMBIENT, Breath, Oh, Ee).morph(56.).amp(510., 555., 3190.).color(-64., 142., 5.8).space(53., 7880., 21., 849.),
    Preset::new("Rain in the Belfry", AMBIENT, Chapel, Ah, Oo).morph(32.).amp(224., 660., 3520.).color(-38., 136., 1.7).space(61., 9610., 24., 775.),
    Preset::new("Reverse Voices", FX, Mixed, Oo, Ah).morph(34.).amp(53., 1040., 2700.).color(-22., 134., 0.).space(54., 8690., 23., 619.).play(Reverse, 50.),
    Preset::new("Inverted Chapel", FX, Chapel, Ah, Oh).morph(21.).amp(35., 1020., 2410.).color(-24., 141., 0.).space(58., 9220., 14., 812.).play(Reverse, 50.),
    Preset::new("Reverse Soprano", FX, Soprano, Ee, Oh).morph(18.).amp(48., 1110., 2220.).color(-16., 141., 0.).space(46., 7300., 28., 543.).play(Reverse, 50.),
    Preset::new("Below the Tape", FX, Deep, Ah, Ah).amp(75., 940., 1750.).color(-50., 115., 0.).space(43., 6710., 14., 644.).play(Reverse, 50.),
    Preset::new("Breath Dust", FX, Inhale, Ah, Ah).amp(48., 340., 1220.).color(-11., 132., 0.).space(34., 5100., 21., 530.),
    Preset::new("Reverse Breath", FX, Inhale, Ah, Ah).amp(18., 1060., 2440.).color(-7., 142., 0.).space(53., 8150., 24., 740.).play(Reverse, 50.),
    Preset::new("Slow Morning", SWELL, Mezzo, Oo, Ah).morph(5.).amp(555., 440., 2610.).color(-39., 127., 3.1).space(46., 7490., 16., 594.),
    Preset::new("Night Passage", AMBIENT, Tenor, Oo, Ah).morph(27.).amp(390., 540., 3210.).color(-47., 127., 4.8).space(47., 7620., 24., 797.),
    Preset::new("Ash and Echoes", FX, Breath, Eh, Oo).morph(40.).amp(61., 970., 2380.).color(-25., 144., 0.).space(57., 8940., 27., 830.).play(Reverse, 50.),
    Preset::new("Aurora Finale", SWELL, Mixed, Oo, Ah).morph(48.).amp(790., 390., 3870.).color(-29., 146., 2.7).space(57., 9580., 17., 733.),
];
