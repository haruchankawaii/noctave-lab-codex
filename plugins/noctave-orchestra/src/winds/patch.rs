use crate::parameter::Parameter;

pub const BEND_CENTER: f32 = 8192. / 16383.;
pub const SOURCE_COUNT: usize = 61;

macro_rules! choices {
    ($name:ident, $($value:ident => $label:literal),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[repr(usize)]
        pub enum $name { $($value),+ }

        impl $name {
            pub const LABELS: &[&str] = &[$($label),+];
            const VALUES: &[Self] = &[$(Self::$value),+];

            pub fn from_index(index: usize) -> Self {
                Self::VALUES[index.min(Self::VALUES.len() - 1)]
            }
        }
    };
}

choices!(Instrument,
    Flute => "Concert Flute",
    ExpressiveFlute => "Expressive Flute",
    Piccolo => "Piccolo",
    Clarinet => "Clarinet",
    Oboe => "Oboe",
    Bassoon => "Bassoon",
    SopranoRecorder => "Soprano Recorder",
    AltoRecorder => "Alto Recorder",
    TenorRecorder => "Tenor Recorder",
    BassRecorder => "Bass Recorder",
    Ocarina => "Concert Ocarina",
    SmallOcarina => "Small Ocarina",
    AltoSax => "Alto Sax",
    TenorSax => "Tenor Sax",
    Saxello => "Saxello",
    Harmonica => "Harmonica",
    Horn => "French Horn",
    MutedHorn => "Muted French Horn",
    Trumpet => "Trumpet",
    StraightTrumpet => "Trumpet (Straight)",
    HarmonTrumpet => "Trumpet (Harmon)",
    Trombone => "Tenor Trombone",
    VintageTrombone => "Vintage Trombone",
    TromboneBuzz => "Trombone Lip Buzz",
    Tuba => "Concert Tuba",
    WarTuba => "War Tuba",
);

choices!(Articulation,
    Sustain => "Sustain",
    Staccato => "Staccato",
    Staccatissimo => "Staccatissimo",
    Vibrato => "Vibrato",
    Marcato => "Marcato",
    Swell => "Swell",
    Fall => "Fall",
);

impl Articulation {
    pub fn sustains(self) -> bool {
        !matches!(self, Self::Staccato | Self::Staccatissimo | Self::Fall)
    }

    pub fn keyswitch(note: i16) -> Option<Self> {
        let index = usize::try_from(note - 12).ok()?;
        Self::VALUES.get(index).copied()
    }
}

choices!(Mode, Poly => "Polyphonic", Legato => "Solo Legato", Reverse => "Reverse");
choices!(Range, Extended => "Extended", Recorded => "Near Recorded");

#[derive(Clone, Copy)]
pub struct Recordings {
    pub sustain: usize,
    pub short: Option<usize>,
    pub vibrato: Option<usize>,
    pub fall: Option<usize>,
    pub very_short: Option<usize>,
}

impl Instrument {
    pub const fn recordings(self) -> Recordings {
        let (sustain, short, vibrato) = match self {
            Self::Flute => (1, Some(2), Some(3)),
            Self::ExpressiveFlute => (60, Some(2), Some(60)),
            Self::Piccolo => (4, Some(5), None),
            Self::Clarinet => (6, Some(7), None),
            Self::Oboe => (8, Some(9), Some(10)),
            Self::Bassoon => (11, Some(12), Some(13)),
            Self::Horn => (14, Some(15), None),
            Self::MutedHorn => (16, None, None),
            Self::Trumpet => (17, Some(18), Some(19)),
            Self::StraightTrumpet => (20, None, None),
            Self::HarmonTrumpet => (21, None, None),
            Self::Trombone => (22, Some(23), Some(24)),
            Self::VintageTrombone => (25, Some(26), Some(27)),
            Self::TromboneBuzz => (29, Some(29), None),
            Self::Tuba => (30, Some(31), None),
            Self::SopranoRecorder => (32, Some(33), None),
            Self::AltoRecorder => (34, Some(35), Some(36)),
            Self::TenorRecorder => (37, Some(38), Some(39)),
            Self::BassRecorder => (40, Some(41), Some(42)),
            Self::Ocarina => (43, None, Some(44)),
            Self::SmallOcarina => (45, Some(46), None),
            Self::TenorSax => (47, Some(48), Some(49)),
            Self::Saxello => (50, Some(51), Some(52)),
            Self::Harmonica => (53, Some(54), Some(55)),
            Self::WarTuba => (56, Some(57), None),
            Self::AltoSax => (59, None, None),
        };
        Recordings {
            sustain,
            short,
            vibrato,
            fall: match self {
                Self::VintageTrombone | Self::TromboneBuzz => Some(28),
                _ => None,
            },
            very_short: match self {
                Self::WarTuba => Some(58),
                _ => None,
            },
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
    Output: Parameter::continuous("Output", "dB", -36., 4.);
    InstrumentA: Parameter::discrete("Instrument A", Instrument::LABELS);
    InstrumentB: Parameter::discrete("Instrument B", Instrument::LABELS);
    Blend: Parameter::continuous("Layer B Mix", "%", 0., 100.);
    Interval: Parameter::continuous("Layer B Pitch", "st", -12., 12.);
    Articulation: Parameter::discrete("Articulation", Articulation::LABELS);
    Mode: Parameter::discrete("Playing Mode", Mode::LABELS);
    Range: Parameter::discrete("Key Range", Range::LABELS);
    Breath: Parameter::continuous("Breath", "%", 0., 100.);
    Attack: Parameter::continuous("Attack", "ms", 0.5, 2_500.);
    Hold: Parameter::continuous("Sustain Hold", "ms", 0., 6_000.);
    Release: Parameter::continuous("Release", "ms", 12., 8_000.);
    Legato: Parameter::continuous("Legato Time", "ms", 8., 210.);
    Vibrato: Parameter::continuous("Vibrato Depth", "ct", 0., 45.);
    Tone: Parameter::continuous("Tone", "%", -100., 100.);
    Width: Parameter::continuous("Stereo Width", "%", 0., 150.);
    Room: Parameter::continuous("Reverb Mix", "%", 0., 95.);
    Decay: Parameter::continuous("Reverb Time", "ms", 220., 12_000.);
    Echo: Parameter::continuous("Echo Mix", "%", 0., 70.);
    Time: Parameter::continuous("Echo Time", "ms", 45., 1_100.);
    BendRange: Parameter::continuous("Bend Range", "st", 1., 12.);
    Bend: Parameter::continuous("Pitch Bend", "%", -100., 100.);
    Wheel: Parameter::continuous("Mod Wheel", "%", 0., 100.);
    Expression: Parameter::continuous("Expression", "%", 0., 100.);
    Pedal: Parameter::continuous("Sustain Pedal", "%", 0., 100.);
}

pub const EDITABLE_END: usize = P::Bend as usize;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Patch(pub [f32; PARAMS.len()]);

impl Patch {
    pub fn from_program(index: usize) -> Self {
        let index = index.min(PRESETS.len() - 1);
        let mut values = [0.; PARAMS.len()];
        values[0] = PARAMS[0].normalized(index as f32);
        values[P::Bend as usize] = BEND_CENTER;
        values[P::Expression as usize] = 1.;
        for (id, plain) in (1..EDITABLE_END).zip(PRESETS[index].values) {
            values[id] = PARAMS[id].normalized(plain);
        }
        Self(values)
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
    pub const fn brass(&self) -> bool {
        self.values[P::InstrumentA as usize - 1] as usize >= Instrument::Horn as usize
    }

    const fn new(
        name: &'static str,
        category: &'static str,
        sound: Instrument,
        art: Articulation,
    ) -> Self {
        let mut preset = Self {
            name,
            category,
            values: [0.; EDITABLE_END - 1],
        };
        preset.set(P::InstrumentA, sound as usize as f32);
        preset.set(P::InstrumentB, sound as usize as f32);
        preset.set(P::Articulation, art as usize as f32);
        preset.set(P::Output, -9.);
        preset.set(P::BendRange, 2.);
        preset.set(P::Legato, 38.);
        let short = matches!(art, Staccato | Staccatissimo | Fall);
        let (attack, release) = if short { (1.8, 128.) } else { (9., 295.) };
        preset
            .air(38., 0.)
            .amp(attack, 0., release)
            .color(0., 100.)
            .space(8., 1250., 0., 360.)
    }

    const fn set(&mut self, id: P, value: f32) {
        self.values[id as usize - 1] = value;
    }

    const fn layer(mut self, sound: Instrument, mix: f32, pitch: f32) -> Self {
        self.set(P::InstrumentB, sound as usize as f32);
        self.set(P::Blend, mix);
        self.set(P::Interval, pitch);
        self
    }

    const fn air(mut self, breath: f32, vibrato: f32) -> Self {
        self.set(P::Breath, breath);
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

    const fn space(mut self, mix: f32, decay: f32, echo: f32, time: f32) -> Self {
        self.set(P::Room, mix);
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

    const fn recorded(mut self) -> Self {
        self.set(P::Range, Range::Recorded as usize as f32);
        self
    }
}

use Articulation::*;
use Instrument::*;

const WOODWIND: &str = "Woodwinds";
const FOLK: &str = "Folk Winds";
const REEDS: &str = "Saxes & Harmonica";
const BRASS: &str = "Brass";
const MUTED: &str = "Muted Brass";
const SHORT: &str = "Shorts & Attacks";
const ENSEMBLE: &str = "Ensembles";
const AMBIENT: &str = "Ambient & FX";

#[rustfmt::skip]
pub const PRESETS: &[Preset] = &[
    Preset::new("Studio Woodwinds", ENSEMBLE, Flute, Sustain).layer(Clarinet, 44., 0.).air(43., 1.).color(0., 113.).space(15., 1860., 0., 370.),
    Preset::new("Cinematic Horns", BRASS, Horn, Swell).layer(Horn, 29., -12.).air(54., 0.).amp(190., 50., 690.).color(-10., 120.).space(28., 3560., 0., 410.),
    Preset::new("Mist Flute", AMBIENT, ExpressiveFlute, Vibrato).layer(AltoRecorder, 26., -12.).air(27., 2.).amp(115., 110., 1570.).color(-34., 128.).space(46., 5200., 15., 537.),
    Preset::new("Concert Flute", WOODWIND, Flute, Sustain).recorded(),
    Preset::new("Flute Cantabile", WOODWIND, Flute, Vibrato).air(32., 0.).amp(16., 0., 415.).space(14., 2080., 0., 355.).play(Mode::Legato, 39.),
    Preset::new("Flute Expressivo", WOODWIND, ExpressiveFlute, Swell).air(57., 0.).amp(108., 0., 425.).space(18., 2210., 0., 380.),
    Preset::new("Piccolo Concert", WOODWIND, Piccolo, Sustain).air(33., 0.).color(-9., 95.).recorded(),
    Preset::new("Piccolo Solo Legato", WOODWIND, Piccolo, Sustain).air(41., 1.5).amp(12., 0., 340.).color(-17., 87.).play(Mode::Legato, 27.),
    Preset::new("Concert Clarinet", WOODWIND, Clarinet, Sustain).recorded(),
    Preset::new("Clarinet Chalumeau", WOODWIND, Clarinet, Sustain).air(20., 0.).amp(24., 0., 384.).color(-30., 84.).play(Mode::Legato, 48.),
    Preset::new("Clarinet Clarion", WOODWIND, Clarinet, Marcato).air(64., 1.).amp(7., 0., 245.).color(18., 101.).space(13., 2110., 0., 370.),
    Preset::new("Orchestral Oboe", WOODWIND, Oboe, Sustain).recorded(),
    Preset::new("Oboe Cantilena", WOODWIND, Oboe, Vibrato).air(31., 0.).amp(12., 0., 425.).color(-12., 96.).play(Mode::Legato, 43.),
    Preset::new("Oboe Principal", WOODWIND, Oboe, Marcato).air(61., 0.).amp(5., 0., 248.).color(9., 95.).space(11., 1700., 0., 401.),
    Preset::new("Orchestral Bassoon", WOODWIND, Bassoon, Sustain).recorded(),
    Preset::new("Bassoon Cantabile", WOODWIND, Bassoon, Vibrato).air(34., 0.).amp(18., 0., 442.).color(-15., 102.).play(Mode::Legato, 47.),
    Preset::new("Bassoon Sforzato", WOODWIND, Bassoon, Marcato).air(69., 0.).amp(4., 0., 260.).color(12., 91.).space(14., 1720., 0., 333.),

    Preset::new("Soprano Recorder", FOLK, SopranoRecorder, Sustain).color(-6., 100.).recorded(),
    Preset::new("Alto Recorder", FOLK, AltoRecorder, Sustain).recorded(),
    Preset::new("Alto Recorder Vibrato", FOLK, AltoRecorder, Vibrato).air(44., 0.).amp(19., 0., 400.).space(21., 2380., 0., 390.),
    Preset::new("Tenor Recorder", FOLK, TenorRecorder, Sustain).recorded(),
    Preset::new("Tenor Recorder Cantabile", FOLK, TenorRecorder, Vibrato).air(34., 0.).amp(16., 0., 358.).color(-10., 87.).play(Mode::Legato, 35.),
    Preset::new("Bass Recorder", FOLK, BassRecorder, Sustain).recorded(),
    Preset::new("Bass Recorder Vibrato", FOLK, BassRecorder, Vibrato).air(35., 0.).color(-16., 107.).amp(20., 0., 435.),
    Preset::new("Ceramic Ocarina", FOLK, Ocarina, Sustain).air(42., 0.).color(-7., 94.).recorded(),
    Preset::new("Ocarina Song", FOLK, Ocarina, Vibrato).air(33., 0.).amp(24., 20., 475.).space(24., 3160., 6., 398.).play(Mode::Legato, 36.),
    Preset::new("Pocket Ocarina", FOLK, SmallOcarina, Sustain).air(36., 0.).color(7., 89.).recorded(),
    Preset::new("Glass Ocarinas", FOLK, SmallOcarina, Vibrato).layer(Ocarina, 62., -12.).air(42., 3.8).amp(18., 0., 548.).color(-12., 128.).space(26., 3210., 8., 365.),

    Preset::new("Alto Sax Studio", REEDS, AltoSax, Sustain).air(44., 0.).space(6., 1150., 0., 350.).recorded(),
    Preset::new("Alto Sax After Hours", REEDS, AltoSax, Vibrato).air(27., 12.).amp(16., 0., 379.).color(-26., 88.).space(18., 2210., 4., 322.).play(Mode::Legato, 41.),
    Preset::new("Alto Sax Edge", REEDS, AltoSax, Marcato).air(89., 6.).amp(4., 0., 231.).color(29., 101.).space(8., 1100., 0., 280.),
    Preset::new("Tenor Sax Studio", REEDS, TenorSax, Sustain).air(49., 0.).recorded(),
    Preset::new("Tenor Sax Ballad", REEDS, TenorSax, Vibrato).air(32., 0.).amp(14., 0., 456.).color(-13., 100.).space(16., 2080., 4., 420.).play(Mode::Legato, 39.),
    Preset::new("Tenor Sax Lead", REEDS, TenorSax, Marcato).air(76., 5.).amp(5., 0., 246.).color(20., 110.).space(10., 1310., 0., 290.),
    Preset::new("Saxello Studio", REEDS, Saxello, Sustain).air(46., 0.).recorded(),
    Preset::new("Saxello Serenade", REEDS, Saxello, Vibrato).air(38., 0.).amp(10., 0., 390.).color(-12., 85.).space(20., 2460., 8., 400.).play(Mode::Legato, 30.),
    Preset::new("Chromatic Harmonica", REEDS, Harmonica, Sustain).air(43., 2.).color(-5., 94.).recorded(),
    Preset::new("Harmonica Blues", REEDS, Harmonica, Vibrato).air(66., 5.5).amp(6., 0., 300.).color(16., 100.).space(12., 1510., 7., 265.).play(Mode::Legato, 18.),
    Preset::new("Harmonica Refrain", REEDS, Harmonica, Marcato).air(60., 0.).amp(4., 0., 277.).color(-6., 92.).space(20., 2360., 10., 371.),

    Preset::new("French Horn Studio", BRASS, Horn, Sustain).air(41., 0.).recorded(),
    Preset::new("French Horn Concert Hall", BRASS, Horn, Sustain).air(53., 0.).amp(19., 30., 610.).color(-10., 110.).space(29., 2930., 0., 390.),
    Preset::new("French Horn Heroic", BRASS, Horn, Marcato).air(76., 0.).amp(5., 0., 364.).color(10., 105.).space(17., 2520., 0., 350.),
    Preset::new("Trumpet Studio", BRASS, Trumpet, Sustain).air(43., 0.).recorded(),
    Preset::new("Trumpet Solo Vibrato", BRASS, Trumpet, Vibrato).air(49., 0.).amp(7., 0., 358.).color(-9., 88.).space(18., 2130., 0., 410.).play(Mode::Legato, 30.),
    Preset::new("Trumpet Fanfare", BRASS, Trumpet, Marcato).air(83., 0.).amp(3., 0., 250.).color(23., 107.).space(19., 2640., 0., 360.),
    Preset::new("Tenor Trombone Studio", BRASS, Trombone, Sustain).air(47., 0.).recorded(),
    Preset::new("Tenor Trombone Singing", BRASS, Trombone, Vibrato).air(37., 0.).amp(12., 0., 398.).color(-14., 100.).play(Mode::Legato, 51.),
    Preset::new("Tenor Trombone Force", BRASS, Trombone, Marcato).air(82., 0.).amp(6., 0., 270.).color(18., 106.).space(16., 2140., 0., 380.),
    Preset::new("Vintage Trombone", BRASS, VintageTrombone, Sustain).air(48., 0.).color(-9., 88.).recorded(),
    Preset::new("Jazz Trombone Vibrato", BRASS, VintageTrombone, Vibrato).air(50., 0.).color(-7., 98.).space(14., 1960., 0., 315.).play(Mode::Legato, 47.),
    Preset::new("Concert Tuba", BRASS, Tuba, Sustain).air(52., 0.).amp(16., 0., 331.).recorded(),
    Preset::new("Concert Tuba Low Anchor", BRASS, Tuba, Sustain).air(63., 0.).amp(20., 35., 469.).color(-55., 78.).space(7., 1330., 0., 360.),
    Preset::new("War Tuba Solo", BRASS, WarTuba, Sustain).air(48., 0.).amp(8., 0., 348.).color(4., 93.).recorded(),
    Preset::new("War Tuba Sforzato", BRASS, WarTuba, Marcato).air(86., 0.).amp(6., 0., 298.).color(16., 103.).space(15., 1980., 0., 335.),
    Preset::new("War Tuba Swell", BRASS, WarTuba, Swell).air(41., 1.).amp(185., 43., 538.).color(-17., 100.).space(20., 2600., 0., 390.),

    Preset::new("Muted French Horn", MUTED, MutedHorn, Sustain).air(43., 0.).recorded(),
    Preset::new("Muted Horn Nocturne", MUTED, MutedHorn, Vibrato).air(23., 3.).amp(29., 0., 515.).color(-24., 96.).space(18., 2750., 0., 410.),
    Preset::new("Straight-Mute Trumpet", MUTED, StraightTrumpet, Sustain).air(55., 0.).recorded(),
    Preset::new("Straight Mute Theater", MUTED, StraightTrumpet, Marcato).air(77., 5.).amp(3., 0., 180.).color(20., 90.).space(10., 1300., 0., 335.),
    Preset::new("Harmon-Mute Trumpet", MUTED, HarmonTrumpet, Sustain).air(45., 0.).color(-7., 98.).recorded(),
    Preset::new("Harmon Blue Hour", MUTED, HarmonTrumpet, Vibrato).air(28., 9.).amp(8., 0., 381.).color(-27., 95.).space(15., 1950., 8., 360.).play(Mode::Legato, 35.),

    Preset::new("Flute Staccato", SHORT, Flute, Staccato).air(44., 0.).color(8., 101.),
    Preset::new("Piccolo Staccatissimo", SHORT, Piccolo, Staccatissimo).air(45., 0.).color(-10., 103.),
    Preset::new("Clarinet Staccato", SHORT, Clarinet, Staccato).air(45., 0.).color(-7., 92.),
    Preset::new("Oboe Staccato", SHORT, Oboe, Staccato).air(44., 0.).color(5., 88.),
    Preset::new("Bassoon Staccato", SHORT, Bassoon, Staccato).air(43., 0.).color(-3., 93.),
    Preset::new("Soprano Recorder Tongue", SHORT, SopranoRecorder, Staccato).color(-5., 96.),
    Preset::new("Alto Recorder Tongue", SHORT, AltoRecorder, Staccato).color(3., 94.),
    Preset::new("Tenor Recorder Tongue", SHORT, TenorRecorder, Staccato).color(2., 90.),
    Preset::new("Bass Recorder Tongue", SHORT, BassRecorder, Staccato).color(5., 94.),
    Preset::new("Pocket Ocarina Pops", SHORT, SmallOcarina, Staccato).color(8., 107.).space(17., 2040., 7., 316.),
    Preset::new("Tenor Sax Punch", SHORT, TenorSax, Staccato).air(72., 0.).color(10., 98.),
    Preset::new("Saxello Syncopation", SHORT, Saxello, Staccato).air(64., 0.).color(5., 95.).space(7., 1080., 0., 300.),
    Preset::new("Harmonica Accents", SHORT, Harmonica, Staccato).air(65., 0.).color(-10., 91.).amp(3., 0., 185.),
    Preset::new("French Horn Staccato", SHORT, Horn, Staccato).air(61., 0.).space(15., 2200., 0., 380.),
    Preset::new("Trumpet Staccato", SHORT, Trumpet, Staccato).air(66., 0.).color(13., 95.),
    Preset::new("Tenor Trombone Staccato", SHORT, Trombone, Staccato).air(67., 0.).color(5., 103.),
    Preset::new("Vintage Trombone Shots", SHORT, VintageTrombone, Staccato).air(72., 0.).color(12., 99.),
    Preset::new("Trombone Recorded Fall", SHORT, VintageTrombone, Fall).air(66., 0.).amp(1.8, 20., 286.).space(12., 1790., 0., 330.),
    Preset::new("Trombone Lip Buzz", SHORT, TromboneBuzz, Staccato).air(74., 0.).color(13., 97.).space(11., 1590., 0., 335.),
    Preset::new("Concert Tuba Staccato", SHORT, Tuba, Staccato).air(65., 0.).color(-9., 93.),
    Preset::new("War Tuba Staccato", SHORT, WarTuba, Staccato).air(74., 0.).color(0., 105.).space(10., 1570., 0., 330.),
    Preset::new("War Tuba Staccatissimo", SHORT, WarTuba, Staccatissimo).air(80., 0.).color(16., 105.).space(7., 1260., 0., 330.),

    Preset::new("Silver Flutes", ENSEMBLE, ExpressiveFlute, Vibrato).layer(Piccolo, 26., 12.).amp(16., 0., 355.).color(-6., 123.).space(20., 2560., 0., 375.),
    Preset::new("Double-Reed Chamber", ENSEMBLE, Oboe, Sustain).layer(Bassoon, 47., -12.).air(35., 0.).color(-10., 114.).space(14., 1980., 0., 410.),
    Preset::new("Clarinet and Bassoon", ENSEMBLE, Clarinet, Sustain).layer(Bassoon, 45., 0.).air(33., 0.).color(-14., 111.).space(16., 2110., 0., 392.),
    Preset::new("Recorder Consort", ENSEMBLE, AltoRecorder, Sustain).layer(BassRecorder, 48., -12.).air(35., 1.).color(-8., 116.).space(25., 2910., 0., 380.),
    Preset::new("Reed Section Unison", ENSEMBLE, AltoSax, Sustain).layer(TenorSax, 48., 0.).air(64., 0.).color(8., 120.).space(13., 1750., 0., 340.),
    Preset::new("Jazz Reeds in Octaves", ENSEMBLE, Saxello, Staccato).layer(TenorSax, 57., -12.).air(63., 0.).color(7., 112.).space(13., 1450., 0., 305.),
    Preset::new("Studio Brass", ENSEMBLE, Trumpet, Sustain).layer(Trombone, 54., -12.).air(59., 0.).color(6., 116.).space(16., 2210., 0., 360.),
    Preset::new("Low Brass Weight", ENSEMBLE, Trombone, Sustain).layer(WarTuba, 57., -12.).air(73., 0.).amp(12., 0., 410.).color(-19., 115.).space(17., 2490., 0., 383.),
    Preset::new("Imperial Fanfare", ENSEMBLE, Trumpet, Marcato).layer(Horn, 48., 0.).air(81., 0.).amp(5., 0., 410.).color(16., 125.).space(24., 3350., 0., 410.),
    Preset::new("Brass Chamber Stabs", ENSEMBLE, Trumpet, Staccato).layer(Trombone, 43., -12.).air(76., 0.).color(11., 115.).space(14., 1800., 0., 340.),
    Preset::new("Muted Brass Duet", ENSEMBLE, HarmonTrumpet, Sustain).layer(MutedHorn, 52., -12.).air(48., 2.).color(-16., 107.).space(14., 2170., 0., 381.),
    Preset::new("Orchestral Tutti Winds", ENSEMBLE, Oboe, Marcato).layer(Horn, 54., 0.).air(65., 0.).amp(8., 25., 473.).color(0., 122.).space(22., 3070., 0., 389.),
    Preset::new("Big Band Answers", ENSEMBLE, TenorSax, Marcato).layer(VintageTrombone, 46., 0.).air(72., 3.).amp(4., 0., 239.).color(10., 125.).space(15., 1910., 0., 286.),

    Preset::new("Breathing Canopy", AMBIENT, Flute, Swell).layer(BassRecorder, 42., -12.).air(18., 3.).amp(510., 330., 2210.).color(-41., 135.).space(54., 6600., 14., 588.),
    Preset::new("Ocarina in the Clouds", AMBIENT, Ocarina, Vibrato).layer(SmallOcarina, 38., 12.).air(39., 1.).amp(115., 110., 1550.).color(-21., 136.).space(52., 5770., 19., 522.),
    Preset::new("Rainwind", AMBIENT, TenorRecorder, Swell).layer(Clarinet, 38., 0.).air(19., 3.).amp(720., 425., 2520.).color(-49., 135.).space(54., 7000., 18., 772.),
    Preset::new("Distant Harmonica", AMBIENT, Harmonica, Vibrato).layer(Flute, 22., 12.).air(39., 3.).amp(102., 0., 1160.).color(-33., 126.).space(42., 4620., 18., 613.),
    Preset::new("Cathedral Brass", AMBIENT, Horn, Swell).layer(Trombone, 45., -12.).air(36., 0.).amp(470., 320., 2510.).color(-32., 134.).space(53., 8090., 10., 615.),
    Preset::new("Blackwater Brass", AMBIENT, Tuba, Swell).layer(MutedHorn, 43., 0.).air(48., 2.).amp(560., 250., 1960.).color(-58., 144.).space(48., 6550., 9., 590.),
    Preset::new("Trumpet at the Horizon", AMBIENT, HarmonTrumpet, Swell).layer(Saxello, 32., -12.).air(27., 5.).amp(235., 90., 1760.).color(-46., 119.).space(47., 6320., 18., 677.),
    Preset::new("Reversed Ocarina", AMBIENT, Ocarina, Sustain).layer(AltoRecorder, 30., 0.).air(43., 0.).amp(21., 0., 891.).color(-11., 132.).space(40., 5310., 13., 533.).play(Mode::Reverse, 38.),
    Preset::new("Reversed Brass Intake", AMBIENT, VintageTrombone, Sustain).layer(Horn, 37., -12.).air(54., 0.).amp(30., 30., 1150.).color(-13., 136.).space(36., 4680., 9., 480.).play(Mode::Reverse, 38.),
    Preset::new("Atlas Wind Stack", AMBIENT, ExpressiveFlute, Swell).layer(MutedHorn, 51., -12.).air(49., 2.).amp(380., 140., 1840.).color(-18., 142.).space(47., 5960., 17., 730.),
    Preset::new("Brass Downfall", AMBIENT, VintageTrombone, Fall).layer(Trumpet, 27., 0.).air(74., 0.).amp(3., 45., 620.).color(14., 128.).space(35., 3910., 13., 425.),
];
