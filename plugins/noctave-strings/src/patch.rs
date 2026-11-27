use crate::parameter::Parameter;

pub const BEND_CENTER: f32 = 8192.0 / 16383.0;
pub const SOURCE_COUNT: usize = 27;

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

choices!(Section,
    Full => "Full Strings",
    SoloViolin => "Solo Violin",
    SoloCello => "Solo Cello",
    Violins => "Violin Section",
    Violas => "Viola Section",
    Cellos => "Cello Section",
    Bass => "Contrabass",
    Chamber => "Chamber Duo",
    Upper => "Upper Strings",
    Low => "Low Strings",
    CelloBlend => "Cello Blend",
    Harmonics => "Cello Harmonics",
    Body => "Cello Body Taps",
);

choices!(Articulation,
    Sustain => "Sustain",
    Short => "Short Bow",
    Pizzicato => "Pizzicato",
    Tremolo => "Tremolo",
    Marcato => "Marcato",
    Swell => "Swell",
    Vibrato => "Vibrato Arco",
);

impl Articulation {
    pub fn sustaining(self) -> bool {
        !matches!(self, Self::Short | Self::Pizzicato)
    }
}

choices!(Mode,
    Poly => "Polyphonic",
    Legato => "Solo Legato",
    Reverse => "Reverse",
);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Family {
    SoloViolin,
    SoloCello,
    Violins,
    Violas,
    Cellos,
    Bass,
    Harmonics,
    Body,
}

impl Family {
    pub fn source(self, art: Articulation) -> usize {
        use Articulation::*;
        match self {
            Self::SoloViolin => match art {
                Short => 2,
                Pizzicato => 3,
                Tremolo => 4,
                _ => 1,
            },
            Self::SoloCello => match art {
                Short => 6,
                Pizzicato => 7,
                _ => 5,
            },
            Self::Violins => match art {
                Short => 9,
                Pizzicato => 10,
                Tremolo => 11,
                _ => 8,
            },
            Self::Violas => match art {
                Short => 13,
                Pizzicato => 14,
                Tremolo => 15,
                _ => 12,
            },
            Self::Cellos => match art {
                Short => 17,
                Pizzicato => 18,
                Tremolo => 19,
                _ => 16,
            },
            Self::Bass => match art {
                Short => 22,
                Pizzicato => 23,
                Tremolo => 24,
                Vibrato => 21,
                _ => 20,
            },
            Self::Harmonics => 25,
            Self::Body => 26,
        }
    }

    pub fn pan(self) -> f32 {
        match self {
            Self::SoloViolin => -0.13,
            Self::SoloCello => 0.09,
            Self::Violins => -0.37,
            Self::Violas => -0.11,
            Self::Cellos => 0.26,
            Self::Bass => 0.39,
            Self::Harmonics | Self::Body => 0.,
        }
    }

    pub fn swell_bow(self) -> bool {
        !matches!(self, Self::Harmonics | Self::Body)
    }
}

impl Section {
    pub fn parts(self, pitch: u8) -> [(Family, f32); 2] {
        use Family::*;
        let single = |family| [(family, 1.), (family, 0.)];
        let pair = |low, high, start: f32, stop: f32| {
            let ratio = ((f32::from(pitch) - start) / (stop - start)).clamp(0., 1.);
            let cross = ratio * ratio * (3. - 2. * ratio);
            [(low, (1. - cross).sqrt()), (high, cross.sqrt())]
        };
        match self {
            Self::Full if pitch < 50 => pair(Bass, Cellos, 36., 48.),
            Self::Full if pitch < 66 => pair(Cellos, Violas, 49., 65.),
            Self::Full => pair(Violas, Violins, 66., 80.),
            Self::Chamber => pair(SoloCello, SoloViolin, 54., 76.),
            Self::Upper => pair(Violas, Violins, 55., 79.),
            Self::Low => pair(Bass, Cellos, 39., 63.),
            Self::CelloBlend => [(SoloCello, 0.81), (Cellos, 0.54)],
            Self::SoloViolin => single(SoloViolin),
            Self::SoloCello => single(SoloCello),
            Self::Violins => single(Violins),
            Self::Violas => single(Violas),
            Self::Cellos => single(Cellos),
            Self::Bass => single(Bass),
            Self::Harmonics => single(Harmonics),
            Self::Body => single(Body),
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
    Section: Parameter::discrete("Section", Section::LABELS);
    Articulation: Parameter::discrete("Articulation", Articulation::LABELS);
    Mode: Parameter::discrete("Playing Mode", Mode::LABELS);
    Dynamics: Parameter::continuous("Bow Dynamics", "%", 0.0, 100.0);
    Attack: Parameter::continuous("Attack", "ms", 0.5, 2_500.0);
    Hold: Parameter::continuous("Sustain Hold", "ms", 0.0, 6_000.0);
    Release: Parameter::continuous("Release", "ms", 12.0, 8_000.0);
    Legato: Parameter::continuous("Legato Time", "ms", 8.0, 210.0);
    Vibrato: Parameter::continuous("Vibrato Depth", "ct", 0.0, 45.0);
    Tone: Parameter::continuous("Tone", "%", -100.0, 100.0);
    Width: Parameter::continuous("Stereo Width", "%", 0.0, 150.0);
    Room: Parameter::continuous("Reverb Mix", "%", 0.0, 95.0);
    Decay: Parameter::continuous("Reverb Time", "ms", 220.0, 12_000.0);
    Echo: Parameter::continuous("Echo Mix", "%", 0.0, 70.0);
    Time: Parameter::continuous("Echo Time", "ms", 45.0, 1_100.0);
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
        section: Section,
        art: Articulation,
    ) -> Self {
        let mut preset = Self {
            name,
            category,
            values: [0.; EDITABLE_END - 1],
        };
        preset.set(P::Section, section as usize as f32);
        preset.set(P::Articulation, art as usize as f32);
        preset.set(P::Output, -9.5);
        preset.set(P::BendRange, 2.);
        preset.set(P::Legato, 45.);
        let short = matches!(art, Articulation::Short | Articulation::Pizzicato);
        let (attack, release) = if short { (1.1, 162.) } else { (17., 520.) };
        preset
            .bow(33., 0.)
            .amp(attack, 0., release)
            .color(0., 100.)
            .space(8., 1550., 0., 360.)
    }

    const fn set(&mut self, parameter: P, value: f32) {
        self.values[parameter as usize - 1] = value;
    }

    const fn bow(mut self, dynamics: f32, vibrato: f32) -> Self {
        self.set(P::Dynamics, dynamics);
        self.set(P::Vibrato, vibrato);
        self
    }

    const fn amp(mut self, attack: f32, hold: f32, release: f32) -> Self {
        self.set(P::Attack, attack);
        self.set(P::Hold, hold);
        self.set(P::Release, release);
        self
    }

    const fn color(mut self, tone: f32, width: f32) -> Self {
        self.set(P::Tone, tone);
        self.set(P::Width, width);
        self
    }

    const fn space(mut self, wet: f32, decay: f32, echo: f32, time: f32) -> Self {
        self.set(P::Room, wet);
        self.set(P::Decay, decay);
        self.set(P::Echo, echo);
        self.set(P::Time, time);
        self
    }

    const fn play(mut self, mode: Mode, transition: f32) -> Self {
        self.set(P::Mode, mode as usize as f32);
        self.set(P::Legato, transition);
        self
    }
}

use Articulation::*;
use Section::*;

const ENSEMBLE: &str = "Ensemble";
const SOLO: &str = "Solo";
const SPICCATO: &str = "Short Bow";
const PLUCKS: &str = "Pizzicato";
const MOVING: &str = "Tremolo";
const AMBIENT: &str = "Ambient";
const EPIC: &str = "Cinematic";
const FX: &str = "Reverse & FX";

#[rustfmt::skip]
pub const PRESETS: &[Preset] = &[
    Preset::new("Studio Strings", ENSEMBLE, Full, Sustain).bow(35., 0.9).amp(19., 0., 620.).space(18., 2350., 0., 360.),
    Preset::new("Intimate Cello", SOLO, SoloCello, Sustain).bow(20., 3.8).amp(15., 0., 580.).color(-24., 76.).space(14., 1900., 0., 360.).play(Mode::Legato, 49.),
    Preset::new("Wide Swell", AMBIENT, Full, Swell).bow(19., 2.5).amp(625., 430., 2840.).color(-28., 138.).space(51., 7450., 13., 603.),
    Preset::new("Dark Tremolo", MOVING, Low, Tremolo).bow(32., 0.).amp(70., 185., 1430.).color(-56., 132.).space(36., 5600., 7., 489.),
    Preset::new("Solo Violin Natural", SOLO, SoloViolin, Sustain).bow(32., 0.).space(8., 1800., 0., 390.),
    Preset::new("Solo Cello Natural", SOLO, SoloCello, Sustain).bow(29., 0.).space(6., 1610., 0., 360.),
    Preset::new("Violin Section", ENSEMBLE, Violins, Sustain).bow(38., 0.).space(14., 2100., 0., 360.),
    Preset::new("Viola Section", ENSEMBLE, Violas, Sustain).bow(37., 0.).color(-8., 102.).space(12., 1950., 0., 360.),
    Preset::new("Cello Section", ENSEMBLE, Cellos, Sustain).bow(35., 0.).color(-13., 104.).space(13., 2250., 0., 360.),
    Preset::new("Contrabass Arco", SOLO, Bass, Sustain).bow(34., 0.).amp(28., 0., 620.).color(-13., 92.).space(8., 1620., 0., 360.),
    Preset::new("Contrabass Vibrato", SOLO, Bass, Vibrato).bow(41., 0.4).amp(20., 0., 640.).color(-15., 95.).space(11., 1920., 0., 380.),
    Preset::new("Chamber Duo", ENSEMBLE, Chamber, Sustain).bow(31., 2.).color(-4., 98.).space(17., 2310., 0., 350.),
    Preset::new("Upper Strings", ENSEMBLE, Upper, Sustain).bow(42., 0.).color(2., 115.).space(19., 2820., 0., 410.),
    Preset::new("Low Strings", ENSEMBLE, Low, Sustain).bow(37., 0.).color(-26., 102.).space(10., 2250., 0., 410.),
    Preset::new("Close & Room Cellos", ENSEMBLE, CelloBlend, Sustain).bow(28., 2.1).amp(28., 0., 730.).color(-20., 115.).space(19., 2900., 0., 410.),
    Preset::new("Solo Violin Spiccato", SPICCATO, SoloViolin, Short).color(8., 85.).space(12., 1580., 0., 330.),
    Preset::new("Solo Cello Staccato", SPICCATO, SoloCello, Short).color(-10., 79.).space(9., 1420., 0., 330.),
    Preset::new("Violin Section Spiccato", SPICCATO, Violins, Short).color(10., 108.).space(12., 1650., 0., 400.),
    Preset::new("Viola Section Spiccato", SPICCATO, Violas, Short).color(-2., 106.).space(13., 1660., 0., 400.),
    Preset::new("Cello Section Spiccato", SPICCATO, Cellos, Short).amp(1.5, 30., 180.).color(-9., 111.).space(10., 1780., 0., 420.),
    Preset::new("Contrabass Spiccato", SPICCATO, Bass, Short).amp(2., 32., 200.).color(-15., 90.).space(10., 1750., 0., 420.),
    Preset::new("Chamber Spiccato", SPICCATO, Full, Short).amp(1.4, 12., 156.).color(7., 108.).space(16., 2090., 0., 390.),
    Preset::new("Solo Violin Pizz", PLUCKS, SoloViolin, Pizzicato).color(5., 91.).space(10., 1670., 0., 390.),
    Preset::new("Solo Cello Pizz", PLUCKS, SoloCello, Pizzicato).amp(0.65, 40., 235.).color(-8., 82.).space(9., 1620., 0., 410.),
    Preset::new("Violin Section Pizz", PLUCKS, Violins, Pizzicato).amp(0.75, 20., 192.).color(6., 112.).space(15., 2110., 0., 420.),
    Preset::new("Viola Section Pizz", PLUCKS, Violas, Pizzicato).amp(0.85, 30., 209.).color(-4., 103.).space(14., 2120., 0., 420.),
    Preset::new("Cello Section Pizz", PLUCKS, Cellos, Pizzicato).amp(0.9, 50., 225.).color(-16., 103.).space(14., 2210., 0., 420.),
    Preset::new("Contrabass Pizz", PLUCKS, Bass, Pizzicato).amp(1.4, 85., 262.).color(-20., 75.).space(8., 1900., 0., 420.),
    Preset::new("Chamber Pizzicato", PLUCKS, Full, Pizzicato).amp(1., 30., 195.).color(3., 116.).space(17., 2540., 0., 420.),
    Preset::new("Solo Violin Tremolo", MOVING, SoloViolin, Tremolo).bow(32., 0.).amp(13., 0., 450.).space(12., 1880., 0., 380.),
    Preset::new("Violin Section Tremolo", MOVING, Violins, Tremolo).bow(44., 0.).amp(16., 0., 570.).space(21., 2720., 0., 380.),
    Preset::new("Viola Section Tremolo", MOVING, Violas, Tremolo).bow(38., 0.).amp(20., 0., 565.).color(-10., 109.).space(15., 2420., 0., 380.),
    Preset::new("Cello Section Tremolo", MOVING, Cellos, Tremolo).bow(42., 0.).amp(24., 0., 640.).color(-13., 106.).space(17., 2390., 0., 380.),
    Preset::new("Contrabass Tremolo", MOVING, Bass, Tremolo).bow(39., 0.).amp(28., 40., 640.).color(-24., 92.).space(13., 1980., 0., 390.),
    Preset::new("Close Cello Tremolo", MOVING, SoloCello, Tremolo).bow(32., 0.).amp(25., 0., 580.).color(-23., 90.).space(14., 2180., 0., 390.),
    Preset::new("Cello Harmonic Slides", FX, Harmonics, Sustain).amp(3., 410., 760.).color(-13., 109.).space(23., 3150., 11., 465.),
    Preset::new("Cello Body Taps", FX, Body, Pizzicato).amp(0.52, 145., 196.).color(1., 88.).space(7., 1430., 0., 390.),
    Preset::new("First Chair Legato", SOLO, SoloViolin, Sustain).bow(39., 1.8).amp(17., 0., 530.).color(2., 98.).space(18., 2490., 0., 420.).play(Mode::Legato, 36.),
    Preset::new("Quiet Bow Close", SOLO, SoloCello, Sustain).bow(11., 0.).amp(38., 0., 475.).color(-43., 71.).space(9., 1890., 0., 420.).play(Mode::Legato, 72.),
    Preset::new("Rosin and Air", SOLO, SoloViolin, Sustain).bow(55., 4.).amp(11., 0., 560.).color(21., 89.).space(13., 2240., 0., 420.).play(Mode::Legato, 42.),
    Preset::new("Pavement Cello", SOLO, SoloCello, Marcato).bow(67., 2.1).amp(5., 25., 340.).color(9., 91.).space(10., 1850., 0., 395.).play(Mode::Legato, 29.),
    Preset::new("Deep Bow Solitude", SOLO, Bass, Vibrato).bow(22., 1.6).amp(59., 150., 1350.).color(-47., 82.).space(28., 3895., 0., 420.).play(Mode::Legato, 67.),
    Preset::new("Violet Countermelody", SOLO, Chamber, Sustain).bow(24., 5.6).amp(61., 0., 980.).color(-34., 96.).space(26., 3720., 15., 389.).play(Mode::Legato, 97.),
    Preset::new("Close Quartet", ENSEMBLE, Full, Sustain).bow(26., 0.).amp(22., 0., 470.).color(-17., 85.).space(4., 1100., 0., 420.),
    Preset::new("Balcony Strings", ENSEMBLE, Full, Vibrato).bow(51., 1.5).amp(42., 95., 1110.).color(-11., 140.).space(37., 4420., 0., 420.),
    Preset::new("Silk Voicing", ENSEMBLE, Upper, Sustain).bow(25., 2.9).amp(101., 35., 1020.).color(-31., 118.).space(27., 3360., 7., 520.),
    Preset::new("Cello Counterpoint", ENSEMBLE, CelloBlend, Marcato).bow(54., 1.7).amp(6.5, 0., 430.).color(-17., 105.).space(16., 2490., 0., 400.),
    Preset::new("Grand Marcato", EPIC, Full, Marcato).bow(69., 1.6).amp(2.8, 65., 710.).color(7., 129.).space(31., 4000., 8., 390.),
    Preset::new("Blackwood Marcato", EPIC, Low, Marcato).bow(70., 0.7).amp(4.5, 80., 850.).color(-37., 111.).space(24., 3820., 0., 420.),
    Preset::new("Overture Accent", EPIC, Upper, Marcato).bow(71., 1.2).amp(3.1, 45., 620.).color(15., 130.).space(30., 3580., 4., 284.),
    Preset::new("Empty Theater", EPIC, Full, Swell).bow(25., 2.2).amp(215., 180., 1680.).color(-36., 133.).space(43., 6640., 5., 427.),
    Preset::new("Cold Read", SPICCATO, Upper, Short).amp(0.55, 17., 105.).color(24., 99.).space(7., 1330., 0., 420.),
    Preset::new("Under the Floor", SPICCATO, Low, Short).amp(1.85, 33., 175.).color(-48., 95.).space(18., 2860., 27., 160.),
    Preset::new("Needle Arpeggios", SPICCATO, Violins, Short).amp(0.56, 23., 170.).color(19., 123.).space(22., 2680., 43., 305.),
    Preset::new("Drystone Rhythm", SPICCATO, CelloBlend, Short).amp(1.2, 45., 210.).color(-24., 109.).space(12., 2300., 23., 297.),
    Preset::new("Plectrum Waltz", PLUCKS, Chamber, Pizzicato).amp(0.65, 35., 305.).color(8., 104.).space(24., 2920., 18., 408.),
    Preset::new("Ribbon Hall Pizz", PLUCKS, Upper, Pizzicato).amp(1.6, 180., 580.).color(-20., 136.).space(39., 4480., 25., 506.),
    Preset::new("Wooden Clock", PLUCKS, Low, Pizzicato).amp(0.74, 22., 149.).color(-6., 87.).space(8., 1480., 21., 201.),
    Preset::new("Lantern Plucks", PLUCKS, CelloBlend, Pizzicato).amp(2.2, 87., 390.).color(-33., 116.).space(29., 3420., 20., 345.),
    Preset::new("Glass Edge Tremolo", MOVING, Upper, Tremolo).bow(67., 1.1).amp(26., 0., 720.).color(18., 128.).space(25., 3890., 12., 421.),
    Preset::new("Shiver Under Snow", MOVING, Full, Tremolo).bow(21., 0.8).amp(143., 250., 1920.).color(-40., 128.).space(47., 6800., 11., 665.),
    Preset::new("Flaring Tremolo", EPIC, Full, Tremolo).bow(83., 0.4).amp(29., 76., 880.).color(9., 136.).space(32., 4600., 7., 375.),
    Preset::new("Distant Tremolo", MOVING, Violas, Tremolo).bow(28., 2.7).amp(91., 180., 1500.).color(-51., 134.).space(46., 6650., 26., 740.),
    Preset::new("Soft Horizon", AMBIENT, Upper, Swell).bow(16., 1.7).amp(480., 300., 3200.).color(-44., 132.).space(44., 7040., 22., 540.),
    Preset::new("Tidal Cellos", AMBIENT, CelloBlend, Swell).bow(22., 6.8).amp(590., 630., 3420.).color(-52., 137.).space(48., 8420., 13., 598.),
    Preset::new("Dawn Under Glass", AMBIENT, Chamber, Swell).bow(18., 3.9).amp(470., 330., 2500.).color(-17., 129.).space(51., 7620., 17., 580.),
    Preset::new("Cloud Chamber", AMBIENT, Violas, Sustain).bow(21., 5.8).amp(675., 800., 3720.).color(-52., 136.).space(58., 8900., 21., 735.),
    Preset::new("Dust on the Window", AMBIENT, SoloViolin, Swell).bow(19., 4.2).amp(450., 423., 2200.).color(-46., 122.).space(47., 7020., 23., 405.).play(Mode::Legato, 119.),
    Preset::new("Deep Salt", AMBIENT, Bass, Sustain).bow(17., 2.4).amp(580., 515., 4100.).color(-64., 123.).space(49., 8110., 16., 863.),
    Preset::new("Winter Colors", AMBIENT, Violins, Swell).bow(28., 2.8).amp(485., 450., 2420.).color(-30., 140.).space(54., 8400., 12., 645.),
    Preset::new("Half Awake", AMBIENT, SoloCello, Sustain).bow(25., 5.4).amp(316., 435., 2290.).color(-45., 131.).space(45., 6010., 23., 677.),
    Preset::new("Seismic Crescendo", EPIC, Low, Swell).bow(30., 0.65).amp(295., 350., 1510.).color(-44., 129.).space(39., 5960., 16., 584.),
    Preset::new("Falling Cathedral", EPIC, Full, Swell).bow(37., 2.6).amp(210., 460., 2890.).color(-15., 142.).space(56., 9050., 12., 697.),
    Preset::new("Reverse Chamber", FX, Chamber, Sustain).amp(63., 985., 1830.).color(-19., 128.).space(43., 6540., 21., 490.).play(Mode::Reverse, 45.),
    Preset::new("Reverse Cello Lead", FX, SoloCello, Sustain).amp(38., 1130., 2410.).color(-22., 121.).space(48., 7340., 12., 540.).play(Mode::Reverse, 45.),
    Preset::new("Tremolo in Reverse", FX, Violins, Tremolo).amp(62., 960., 2300.).color(-21., 141.).space(53., 8680., 22., 850.).play(Mode::Reverse, 45.),
    Preset::new("Countercurrent", FX, Low, Vibrato).amp(79., 1220., 2270.).color(-49., 131.).space(47., 6950., 21., 620.).play(Mode::Reverse, 45.),
    Preset::new("Resonant Cello Glass", FX, Harmonics, Sustain).amp(21., 1030., 2490.).color(-29., 136.).space(57., 9020., 32., 738.).play(Mode::Reverse, 45.),
    Preset::new("Knocks in the Hall", FX, Body, Pizzicato).amp(0.85, 180., 440.).color(-31., 130.).space(39., 5360., 45., 307.),
    Preset::new("Late Resolve", AMBIENT, Full, Sustain).bow(15., 1.05).amp(719., 751., 3890.).color(-51., 145.).space(56., 9450., 21., 812.),
];
