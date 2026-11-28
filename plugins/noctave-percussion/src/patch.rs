use crate::parameter::Parameter;

pub const BEND_CENTER: f32 = 8192. / 16383.;
pub const SOURCE_COUNT: usize = 70;

macro_rules! choices {
    ($name:ident, $($value:ident => $label:literal),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[repr(usize)]
        pub enum $name { $($value),+ }

        impl $name {
            pub const LABELS: &[&str] = &[$($label),+];
            pub const VALUES: &[Self] = &[$(Self::$value),+];

            pub fn from_index(index: usize) -> Self {
                Self::VALUES[index.min(Self::VALUES.len() - 1)]
            }
        }
    };
}

choices!(Sound,
    Timpani => "Timpani",
    ConcertBass => "Gran Cassa",
    DeepBass => "Deep Bass Drum",
    BassRub => "Bass Drum Rub",
    LowTom => "Low Tenor Tom",
    HighTom => "High Tenor Tom",
    Snare => "Concert Snare",
    SnareOff => "Snare Wires Off",
    SnareTap => "Snare Taps",
    RopeLow => "Rope Snare Low",
    RopeHigh => "Rope Snare High",
    RopeStick => "Rope Sidestick",
    CymbalLarge => "Sus. Cymbal 1",
    CymbalSmall => "Sus. Cymbal 2",
    CymbalBell => "Cymbal Bell 1",
    CymbalBellSmall => "Cymbal Bell 2",
    CymbalBow => "Bowed Cymbal 1",
    CymbalBowSmall => "Bowed Cymbal 2",
    Clash => "Clash Cymbals 1",
    ClashBright => "Clash Cymbals 2",
    Gong => "Concert Gong",
    GongSmall => "Small Gong",
    WindGong => "Wind Gong 20 in",
    Tam22 => "Tam-tam 22 in",
    Tam28 => "Tam-tam 28 in",
    Tam40 => "Tam-tam 40 in",
    Anvil => "Anvil",
    Brake => "Brake Drum",
    BellTree => "Bell Tree",
    MarkTree => "Mark Tree",
    MarkTreeScatter => "Mark Tree Scatter",
    Woodblock => "Woodblock",
    SlitLow => "Slit Drum Low",
    SlitHigh => "Slit Drum High",
    Frame => "Frame Drum",
    Tambourine => "Tambourine",
    Ocean => "Ocean Drum",
    TaikoOne => "Taiko 1",
    TaikoTwo => "Taiko 2",
    TaikoOneHigh => "Taiko 1 High",
    TaikoTwoHigh => "Taiko 2 High",
    TaikoSticks => "Taiko Sticks",
);

choices!(Articulation,
    Auto => "Auto",
    Hit => "Strike",
    Alternate => "Alternate",
    Roll => "Roll",
    Swell => "Swell",
    Damped => "Damped",
    Reverse => "Reverse",
);

impl Articulation {
    pub fn keyswitch(pitch: i16) -> Option<Self> {
        let index = usize::try_from(pitch - 12).ok()?;
        Self::VALUES.get(index).copied()
    }
}

choices!(Layout,
    Solo => "Solo / Layered",
    Orchestra => "Orchestra Kit",
    TaikoKit => "Taiko Kit",
    Cinematic => "Cinematic Kit",
    Metals => "Metals Kit",
    Hand => "Hand Percussion",
);

choices!(Tail, Ring => "Ring Out", Gate => "Key Release");

#[derive(Clone, Copy)]
pub struct Recordings {
    pub hit: usize,
    pub alternate: usize,
    pub roll: usize,
    pub swell: [usize; 3],
    pub muted: usize,
}

impl Sound {
    pub fn recordings(self) -> Recordings {
        let (hit, alternate, roll, swell, muted) = match self {
            Self::Timpani => (1, 0, 2, [0; 3], 0),
            Self::ConcertBass => (3, 4, 5, [6, 7, 7], 0),
            Self::DeepBass => (4, 3, 5, [6, 7, 7], 0),
            Self::BassRub => (8, 0, 0, [0; 3], 0),
            Self::LowTom => (9, 0, 0, [0; 3], 0),
            Self::HighTom => (10, 0, 0, [0; 3], 0),
            Self::Snare => (11, 12, 13, [0; 3], 14),
            Self::SnareOff => (12, 14, 0, [0; 3], 14),
            Self::SnareTap => (14, 0, 0, [0; 3], 14),
            Self::RopeLow => (15, 17, 0, [0; 3], 17),
            Self::RopeHigh => (16, 17, 0, [0; 3], 17),
            Self::RopeStick => (17, 0, 0, [0; 3], 17),
            Self::CymbalLarge => (18, 19, 21, [22, 23, 24], 0),
            Self::CymbalSmall => (27, 28, 30, [31, 32, 33], 0),
            Self::CymbalBell => (20, 19, 21, [22, 23, 24], 0),
            Self::CymbalBellSmall => (29, 28, 30, [31, 32, 33], 0),
            Self::CymbalBow => (25, 26, 0, [0; 3], 0),
            Self::CymbalBowSmall => (34, 35, 0, [0; 3], 0),
            Self::Clash => (36, 38, 0, [0; 3], 37),
            Self::ClashBright => (38, 36, 0, [0; 3], 37),
            Self::Gong => (39, 41, 0, [0; 3], 0),
            Self::GongSmall => (40, 0, 0, [0; 3], 0),
            Self::WindGong => (42, 43, 0, [0; 3], 0),
            Self::Tam22 => (44, 45, 0, [0; 3], 0),
            Self::Tam28 => (46, 47, 0, [0; 3], 0),
            Self::Tam40 => (48, 49, 0, [0; 3], 0),
            Self::Anvil => (50, 0, 0, [0; 3], 0),
            Self::Brake => (51, 52, 0, [0; 3], 0),
            Self::BellTree => (53, 0, 0, [0; 3], 0),
            Self::MarkTree => (54, 55, 0, [0; 3], 0),
            Self::MarkTreeScatter => (56, 54, 0, [0; 3], 0),
            Self::Woodblock => (57, 0, 0, [0; 3], 57),
            Self::SlitLow => (58, 59, 0, [0; 3], 0),
            Self::SlitHigh => (59, 58, 0, [0; 3], 0),
            Self::Frame => (60, 61, 0, [0; 3], 61),
            Self::Tambourine => (62, 0, 63, [0; 3], 0),
            Self::Ocean => (64, 0, 0, [0; 3], 0),
            Self::TaikoOne => (65, 67, 0, [0; 3], 0),
            Self::TaikoTwo => (66, 68, 0, [0; 3], 0),
            Self::TaikoOneHigh => (67, 69, 0, [0; 3], 0),
            Self::TaikoTwoHigh => (68, 69, 0, [0; 3], 0),
            Self::TaikoSticks => (69, 0, 0, [0; 3], 69),
        };
        Recordings {
            hit,
            alternate,
            roll,
            swell,
            muted,
        }
    }

    pub fn cymbal(self) -> bool {
        matches!(
            self,
            Self::CymbalLarge
                | Self::CymbalSmall
                | Self::CymbalBell
                | Self::CymbalBellSmall
                | Self::CymbalBow
                | Self::CymbalBowSmall
                | Self::Clash
                | Self::ClashBright
        )
    }
}

#[derive(Clone, Copy)]
pub struct Pad(pub Sound, pub Articulation);

impl Layout {
    pub fn pad(self, key: u8, primary: Sound) -> Option<Pad> {
        use Articulation::*;
        use Sound::*;
        let hit = |sound| Some(Pad(sound, Hit));
        match self {
            Self::Solo => hit(primary),
            Self::Orchestra => match key {
                36 => hit(ConcertBass),
                37 => hit(BassRub),
                38 => hit(Snare),
                39 => hit(SnareTap),
                40 => hit(SnareOff),
                41 => hit(LowTom),
                42 => hit(HighTom),
                43 => Some(Pad(Snare, Roll)),
                44 => hit(RopeLow),
                45 => hit(RopeHigh),
                46 => Some(Pad(DeepBass, Roll)),
                47 => Some(Pad(DeepBass, Swell)),
                48..=59 => hit(Timpani),
                60 => hit(Clash),
                61 => Some(Pad(Clash, Damped)),
                62 => hit(CymbalLarge),
                63 => hit(CymbalBell),
                64 => Some(Pad(CymbalLarge, Roll)),
                65 => Some(Pad(CymbalLarge, Swell)),
                66 => hit(Tam40),
                67 => hit(Gong),
                68 => hit(Anvil),
                69 => hit(BellTree),
                70 => hit(Woodblock),
                71 => hit(Tambourine),
                72 => hit(WindGong),
                73 => hit(Tam22),
                74 => hit(Tam28),
                _ => None,
            },
            Self::TaikoKit => match key {
                36 | 37 | 60 => hit(TaikoOne),
                38 | 39 => hit(TaikoTwo),
                41 | 42 => hit(TaikoOneHigh),
                43 | 44 => hit(TaikoTwoHigh),
                45 | 46 | 61 => hit(TaikoSticks),
                48 | 49 => Some(Pad(TaikoOne, Roll)),
                50 | 51 => Some(Pad(TaikoTwo, Roll)),
                53 => Some(Pad(TaikoOne, Swell)),
                55 => hit(LowTom),
                57 => hit(DeepBass),
                58 => hit(Tam28),
                _ => None,
            },
            Self::Cinematic => match key {
                36 | 60 => hit(DeepBass),
                37 => hit(ConcertBass),
                38 => hit(TaikoOne),
                39 => hit(TaikoTwo),
                40 => hit(TaikoSticks),
                41 => hit(LowTom),
                42 => hit(HighTom),
                43 => Some(Pad(LowTom, Roll)),
                44 => Some(Pad(TaikoTwo, Swell)),
                45 => hit(Tam40),
                46 => hit(Tam28),
                47 => hit(ClashBright),
                48 => hit(Anvil),
                49 => hit(Brake),
                50 => Some(Pad(DeepBass, Swell)),
                51 => Some(Pad(CymbalLarge, Swell)),
                52 => Some(Pad(Tam40, Alternate)),
                53 => Some(Pad(ConcertBass, Reverse)),
                54 => Some(Pad(ClashBright, Reverse)),
                55 => hit(BassRub),
                _ => None,
            },
            Self::Metals => match key {
                36 | 60 => hit(Clash),
                37 => hit(ClashBright),
                38 => Some(Pad(Clash, Damped)),
                39 => hit(CymbalLarge),
                40 => hit(CymbalSmall),
                41 => hit(CymbalBell),
                42 => hit(CymbalBellSmall),
                43 => Some(Pad(CymbalLarge, Swell)),
                44 => Some(Pad(CymbalSmall, Swell)),
                45 => Some(Pad(CymbalLarge, Roll)),
                46 => hit(CymbalBow),
                47 => hit(CymbalBowSmall),
                48 => hit(Gong),
                49 => hit(WindGong),
                50 => hit(Tam22),
                51 => hit(Tam28),
                52 => hit(Tam40),
                53 => Some(Pad(Tam40, Alternate)),
                54 => hit(Anvil),
                55 => hit(Brake),
                56 => hit(MarkTree),
                57 => hit(BellTree),
                58 => hit(MarkTreeScatter),
                59 => Some(Pad(MarkTree, Alternate)),
                _ => None,
            },
            Self::Hand => match key {
                36 | 60 => hit(Frame),
                37 => Some(Pad(Frame, Damped)),
                38 => hit(SlitLow),
                39 => hit(SlitHigh),
                40 => hit(Woodblock),
                41 => hit(Tambourine),
                42 => Some(Pad(Tambourine, Roll)),
                43 => hit(Ocean),
                44 => hit(RopeStick),
                45 => hit(MarkTree),
                46 => hit(BellTree),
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
    Layout: Parameter::discrete("Key Layout", Layout::LABELS);
    SoundA: Parameter::discrete("Sound A", Sound::LABELS);
    SoundB: Parameter::discrete("Sound B", Sound::LABELS);
    Blend: Parameter::continuous("Layer B Mix", "%", 0., 100.);
    Interval: Parameter::continuous("Layer B Pitch", "st", -12., 12.);
    Articulation: Parameter::discrete("Articulation", Articulation::LABELS);
    Tail: Parameter::discrete("Tail Mode", Tail::LABELS);
    Tune: Parameter::continuous("Tuning", "st", -12., 12.);
    Velocity: Parameter::continuous("Velocity Response", "%", 0., 100.);
    Attack: Parameter::continuous("Attack", "ms", 0.5, 2_500.);
    Release: Parameter::continuous("Release", "ms", 12., 8_000.);
    Damping: Parameter::continuous("Damping", "%", 0., 100.);
    Rate: Parameter::continuous("Repeat Rate", "Hz", 3., 30.);
    Rise: Parameter::continuous("Swell Time", "ms", 160., 8_000.);
    Tone: Parameter::continuous("Tone", "%", -100., 100.);
    Width: Parameter::continuous("Stereo Width", "%", 0., 150.);
    Room: Parameter::continuous("Reverb Mix", "%", 0., 95.);
    Decay: Parameter::continuous("Reverb Time", "ms", 220., 12_000.);
    Echo: Parameter::continuous("Echo Mix", "%", 0., 70.);
    Time: Parameter::continuous("Echo Time", "ms", 45., 1_100.);
    BendRange: Parameter::continuous("Bend Range", "st", 1., 12.);
    Bend: Parameter::continuous("Pitch Bend", "%", -100., 100.);
    Wheel: Parameter::continuous("Roll Dynamics", "%", 0., 100.);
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
    const fn new(
        name: &'static str,
        category: &'static str,
        sound: Sound,
        art: Articulation,
    ) -> Self {
        let mut preset = Self {
            name,
            category,
            values: [0.; EDITABLE_END - 1],
        };
        preset.set(P::SoundA, sound as usize as f32);
        preset.set(P::SoundB, sound as usize as f32);
        preset.set(P::Articulation, art as usize as f32);
        preset.set(P::BendRange, 2.);
        preset.set(P::Output, -7.);
        preset
            .amp(1.2, 450., 0., 88.)
            .roll(13., 3_200.)
            .color(0., 0., 100.)
            .space(7., 1_550., 0., 380.)
    }

    const fn set(&mut self, id: P, value: f32) {
        self.values[id as usize - 1] = value;
    }

    const fn map(mut self, layout: Layout) -> Self {
        self.set(P::Layout, layout as usize as f32);
        self
    }

    const fn layer(mut self, sound: Sound, mix: f32, pitch: f32) -> Self {
        self.set(P::SoundB, sound as usize as f32);
        self.set(P::Blend, mix);
        self.set(P::Interval, pitch);
        self
    }

    const fn amp(mut self, attack: f32, release: f32, damping: f32, velocity: f32) -> Self {
        self.set(P::Attack, attack);
        self.set(P::Release, release);
        self.set(P::Damping, damping);
        self.set(P::Velocity, velocity);
        self
    }

    const fn gate(mut self) -> Self {
        self.set(P::Tail, Tail::Gate as usize as f32);
        self
    }

    const fn roll(mut self, rate: f32, rise: f32) -> Self {
        self.set(P::Rate, rate);
        self.set(P::Rise, rise);
        self
    }

    const fn color(mut self, tuning: f32, tone: f32, width: f32) -> Self {
        self.set(P::Tune, tuning);
        self.set(P::Tone, tone);
        self.set(P::Width, width);
        self
    }

    const fn space(mut self, room: f32, decay: f32, echo: f32, time: f32) -> Self {
        self.set(P::Room, room);
        self.set(P::Decay, decay);
        self.set(P::Echo, echo);
        self.set(P::Time, time);
        self
    }
}

use Articulation::*;
use Layout::*;
use Sound::*;

const KIT: &str = "Kits";
const TUNED: &str = "Timpani";
const DRUM: &str = "Concert Drums";
const TAIKO: &str = "Taiko";
const CYMBAL: &str = "Cymbals";
const GONG: &str = "Gongs & Tam-tams";
const HAND: &str = "Hand & Wood";
const METAL: &str = "Metal & Chimes";
const FX: &str = "Cinematic & FX";

#[rustfmt::skip]
pub const PRESETS: &[Preset] = &[
    Preset::new("Studio Orchestra Kit", KIT, ConcertBass, Auto).map(Orchestra).space(13., 2_180., 0., 380.),
    Preset::new("Concert Timpani", TUNED, Timpani, Hit),
    Preset::new("Deep Taiko", TAIKO, TaikoOne, Hit).color(-2., -15., 106.).space(14., 2_360., 0., 380.),
    Preset::new("Post-Rock Crescendo", FX, CymbalLarge, Swell).layer(CymbalSmall, 28., -4.).roll(14., 7_500.).color(0., -23., 131.).space(35., 5_400., 9., 505.),
    Preset::new("Dark Cymbal Swell", CYMBAL, CymbalSmall, Swell).roll(12., 4_080.).color(-2., -46., 116.).space(23., 3_500., 0., 411.),
    Preset::new("Orchestra Chamber Kit", KIT, ConcertBass, Auto).map(Orchestra).color(0., -11., 90.).space(6., 1_280., 0., 350.),
    Preset::new("Orchestra Hall Kit", KIT, DeepBass, Auto).map(Orchestra).color(0., 2., 124.).space(31., 4_100., 0., 403.),
    Preset::new("Taiko Performance Kit", KIT, TaikoOne, Auto).map(TaikoKit).roll(14.5, 2_600.).space(11., 1_620., 0., 386.),
    Preset::new("Taiko Stage Kit", KIT, TaikoTwo, Auto).map(TaikoKit).color(-1., -12., 136.).roll(11., 3_440.).space(29., 3_090., 0., 365.),
    Preset::new("Trailer Percussion Kit", KIT, DeepBass, Auto).map(Cinematic).layer(SlitLow, 14., -4.).color(-1., -12., 121.).space(26., 3_950., 0., 417.),
    Preset::new("Tight Impact Kit", KIT, DeepBass, Auto).map(Cinematic).amp(1., 235., 7., 92.).color(0., 18., 92.).space(9., 1_430., 0., 320.),
    Preset::new("Bronze and Steel Kit", KIT, CymbalLarge, Auto).map(Metals).roll(11., 4_100.).space(18., 2_780., 0., 430.),
    Preset::new("Hall Metals Kit", KIT, CymbalSmall, Auto).map(Metals).roll(11., 7_200.).color(-1., -19., 126.).space(35., 5_300., 0., 451.),
    Preset::new("Hand and Wood Kit", KIT, Frame, Auto).map(Hand).space(12., 2_150., 0., 330.),
    Preset::new("Close Folk Kit", KIT, Frame, Auto).map(Hand).color(0., 1., 84.).amp(1., 180., 13., 97.).space(4., 960., 0., 320.),

    Preset::new("Timpani Chamber", TUNED, Timpani, Hit).amp(2.2, 525., 5., 96.).color(0., -11., 85.).space(9., 1_440., 0., 380.),
    Preset::new("Timpani Principal", TUNED, Timpani, Hit).amp(1., 380., 0., 100.).color(0., 22., 105.).space(17., 2_410., 0., 390.),
    Preset::new("Timpani Dampened", TUNED, Timpani, Damped).amp(1.3, 180., 19., 94.).space(11., 1_760., 0., 344.),
    Preset::new("Timpani Pedal Release", TUNED, Timpani, Hit).amp(1.1, 650., 0., 92.).gate().space(10., 1_810., 0., 340.),
    Preset::new("Timpani Concert Roll", TUNED, Timpani, Roll).amp(13., 465., 0., 91.).space(16., 2_310., 0., 400.),
    Preset::new("Timpani Swell", TUNED, Timpani, Swell).amp(17., 690., 0., 89.).roll(12., 2_830.).space(21., 3_070., 0., 390.),
    Preset::new("Timpani Long Crescendo", TUNED, Timpani, Swell).roll(14., 6_150.).color(0., -15., 124.).space(28., 4_150., 0., 443.),
    Preset::new("Timpani with Gran Cassa", TUNED, Timpani, Hit).layer(ConcertBass, 25., -2.).color(0., -10., 115.).space(14., 2_300., 0., 385.),
    Preset::new("Timpani with Anvil", TUNED, Timpani, Hit).layer(Anvil, 21., 0.).amp(1., 360., 2., 94.).color(0., 10., 117.).space(18., 2_580., 0., 405.),

    Preset::new("Gran Cassa Concert", DRUM, ConcertBass, Hit).space(13., 2_190., 0., 376.),
    Preset::new("Gran Cassa Dry", DRUM, ConcertBass, Hit).amp(1., 272., 3., 98.).color(0., 3., 90.).space(0., 1_300., 0., 348.),
    Preset::new("Gran Cassa Mallet Roll", DRUM, DeepBass, Roll).amp(12., 590., 0., 93.).color(0., -11., 112.).space(18., 2_480., 0., 393.),
    Preset::new("Gran Cassa Crescendo", DRUM, DeepBass, Swell).roll(11.5, 4_100.).color(0., -13., 110.).space(24., 3_920., 0., 420.),
    Preset::new("Quick Bass Drum Swell", DRUM, ConcertBass, Swell).roll(13.9, 1_460.).amp(10., 320., 0., 93.).space(14., 2_090., 0., 330.),
    Preset::new("Gran Cassa Room", DRUM, DeepBass, Hit).color(-2., -15., 123.).space(23., 3_160., 0., 395.),
    Preset::new("Concert Snare", DRUM, Snare, Hit).amp(1., 260., 2., 99.).space(11., 1_680., 0., 350.),
    Preset::new("Concert Snare Buzz Roll", DRUM, Snare, Roll).amp(8., 360., 0., 96.).space(15., 2_120., 0., 355.),
    Preset::new("Snare Wires Off", DRUM, SnareOff, Hit).color(0., 2., 93.).space(8., 1_470., 0., 380.),
    Preset::new("Snare Ghost Taps", DRUM, SnareTap, Hit).amp(1.3, 165., 12., 98.).space(5., 1_240., 0., 335.),
    Preset::new("Rope Snare Low", DRUM, RopeLow, Hit).space(12., 1_950., 0., 402.),
    Preset::new("Rope Snare High", DRUM, RopeHigh, Hit).color(0., 4., 98.).space(12., 1_950., 0., 402.),
    Preset::new("Rope Snare Sidestick", DRUM, RopeStick, Hit).amp(1., 150., 11., 96.).color(0., 8., 91.).space(6., 1_210., 0., 355.),
    Preset::new("Low Tenor Tom", DRUM, LowTom, Hit).amp(1.1, 245., 4., 98.).space(10., 1_760., 0., 370.),
    Preset::new("High Tenor Tom", DRUM, HighTom, Hit).amp(1.1, 220., 6., 98.).color(0., 7., 99.).space(10., 1_760., 0., 370.),
    Preset::new("Tenor Toms in Unison", DRUM, LowTom, Hit).layer(HighTom, 43., 0.).color(0., 8., 131.).space(18., 2_430., 0., 425.),
    Preset::new("Tenor Drum Roll", DRUM, LowTom, Roll).layer(HighTom, 35., 0.).roll(15.5, 2_630.).amp(1.5, 258., 2., 88.).space(15., 2_120., 0., 320.),

    Preset::new("Taiko One Close", TAIKO, TaikoOne, Hit).color(0., 2., 92.).space(5., 1_270., 0., 360.),
    Preset::new("Taiko Two Close", TAIKO, TaikoTwo, Hit).color(0., 3., 95.).space(5., 1_270., 0., 360.),
    Preset::new("Taiko One High", TAIKO, TaikoOneHigh, Hit).color(0., 9., 105.).space(11., 1_730., 0., 388.),
    Preset::new("Taiko Two High", TAIKO, TaikoTwoHigh, Hit).color(0., 13., 104.).space(11., 1_730., 0., 388.),
    Preset::new("Taiko Sticks", TAIKO, TaikoSticks, Hit).amp(1., 190., 5., 96.).color(0., 10., 97.).space(9., 1_710., 0., 380.),
    Preset::new("Taiko Twin Heads", TAIKO, TaikoOne, Hit).layer(TaikoTwo, 42., -2.).color(0., 5., 126.).space(18., 2_460., 0., 410.),
    Preset::new("Taiko Ensemble Wide", TAIKO, TaikoTwo, Hit).layer(TaikoOneHigh, 45., 0.).color(-1., 8., 140.).space(28., 3_290., 0., 418.),
    Preset::new("Taiko Two-Hand Roll", TAIKO, TaikoOne, Roll).roll(14.3, 2_500.).amp(1.4, 260., 4., 91.).space(14., 2_050., 0., 380.),
    Preset::new("Taiko Answering Roll", TAIKO, TaikoTwo, Roll).layer(TaikoSticks, 24., 0.).roll(12., 3_200.).color(0., 3., 128.).space(18., 2_430., 0., 395.),
    Preset::new("Taiko Rising Ensemble", TAIKO, TaikoOne, Swell).layer(TaikoTwoHigh, 34., -3.).roll(14.2, 2_670.).amp(1.2, 418., 2., 93.).space(25., 3_180., 0., 430.),
    Preset::new("Taiko Low and Dry", TAIKO, TaikoTwo, Hit).amp(1., 211., 11., 98.).color(-3., -19., 82.).space(4., 1_110., 0., 385.),
    Preset::new("Taiko and Gran Cassa", TAIKO, TaikoOne, Hit).layer(DeepBass, 37., -3.).color(-1., -18., 123.).space(23., 3_120., 0., 408.),

    Preset::new("Suspended Cymbal Mallet", CYMBAL, CymbalLarge, Hit).color(0., -7., 111.),
    Preset::new("Suspended Cymbal Stick", CYMBAL, CymbalLarge, Alternate).color(0., 7., 110.).space(10., 1_810., 0., 395.),
    Preset::new("Suspended Cymbal Bell", CYMBAL, CymbalBell, Hit).color(0., 10., 99.),
    Preset::new("Small Suspended Cymbal", CYMBAL, CymbalSmall, Hit).color(0., 3., 109.),
    Preset::new("Small Cymbal Stick", CYMBAL, CymbalSmall, Alternate).color(0., 12., 105.).space(9., 1_770., 0., 350.),
    Preset::new("Small Cymbal Bell", CYMBAL, CymbalBellSmall, Hit).color(0., 16., 102.),
    Preset::new("Suspended Cymbal Roll", CYMBAL, CymbalLarge, Roll).amp(10., 620., 0., 85.).space(11., 2_150., 0., 398.),
    Preset::new("Small Cymbal Roll", CYMBAL, CymbalSmall, Roll).amp(8., 540., 0., 87.).color(0., 4., 114.).space(15., 2_530., 0., 399.),
    Preset::new("Cymbal Swell Short", CYMBAL, CymbalLarge, Swell).roll(12., 1_500.).space(12., 2_200., 0., 389.),
    Preset::new("Cymbal Swell Four Seconds", CYMBAL, CymbalLarge, Swell).roll(12., 4_000.).space(20., 3_060., 0., 422.),
    Preset::new("Cymbal Swell Long", CYMBAL, CymbalLarge, Swell).roll(12., 7_500.).space(19., 2_860., 0., 440.),
    Preset::new("Bowed Cymbal Tension", CYMBAL, CymbalBow, Hit).amp(24., 1_060., 0., 83.).color(-2., -10., 126.).space(27., 3_760., 10., 480.),
    Preset::new("Bowed Cymbal Scrape", CYMBAL, CymbalBowSmall, Alternate).color(0., 7., 113.).space(13., 2_090., 7., 324.),
    Preset::new("Orchestral Piatti", CYMBAL, Clash, Hit).color(0., -1., 118.).space(13., 2_130., 0., 402.),
    Preset::new("Bright Piatti", CYMBAL, ClashBright, Hit).color(0., 16., 127.).space(16., 2_370., 0., 392.),
    Preset::new("Damped Piatti", CYMBAL, Clash, Damped).amp(1., 220., 5., 95.).color(0., 5., 114.).space(8., 1_560., 0., 352.),

    Preset::new("Concert Gong", GONG, Gong, Hit).color(0., 0., 112.).space(12., 2_510., 0., 410.),
    Preset::new("Small Gong", GONG, GongSmall, Hit).color(0., 3., 112.).space(10., 2_100., 0., 413.),
    Preset::new("Gong Scrape", GONG, Gong, Alternate).color(0., -10., 117.).space(26., 3_770., 9., 439.),
    Preset::new("Wind Gong", GONG, WindGong, Hit).color(0., 9., 110.).space(11., 1_980., 0., 383.),
    Preset::new("Wind Gong Bow", GONG, WindGong, Alternate).color(-1., -7., 122.).space(21., 3_420., 11., 441.),
    Preset::new("Tam-tam 22", GONG, Tam22, Hit).space(12., 2_120., 0., 403.),
    Preset::new("Tam-tam 28", GONG, Tam28, Hit).space(14., 2_640., 0., 415.),
    Preset::new("Tam-tam 40", GONG, Tam40, Hit).color(0., -5., 113.).space(14., 2_920., 0., 435.),
    Preset::new("Bowed Tam-tam 22", GONG, Tam22, Alternate).color(0., 3., 112.).space(19., 3_080., 8., 475.),
    Preset::new("Bowed Tam-tam 28", GONG, Tam28, Alternate).color(0., -12., 121.).space(21., 3_540., 9., 490.),
    Preset::new("Bowed Tam-tam 40", GONG, Tam40, Alternate).color(-1., -19., 125.).space(25., 4_180., 9., 536.),

    Preset::new("Anvil Strike", METAL, Anvil, Hit).color(0., 8., 110.).space(17., 2_530., 0., 380.),
    Preset::new("Brake Drum Hammer", METAL, Brake, Hit).color(0., 12., 106.).space(11., 1_920., 0., 350.),
    Preset::new("Bowed Brake Drum", METAL, Brake, Alternate).amp(17., 950., 0., 87.).color(-1., -12., 129.).space(29., 4_520., 14., 513.),
    Preset::new("Bell Tree Brush", METAL, BellTree, Hit).color(0., 4., 115.).space(15., 2_370., 6., 402.),
    Preset::new("Mark Tree Up", METAL, MarkTree, Hit).color(0., 4., 112.).space(15., 2_410., 4., 390.),
    Preset::new("Mark Tree Down", METAL, MarkTree, Alternate).color(0., 1., 118.).space(18., 2_660., 6., 405.),
    Preset::new("Mark Tree Scatter", METAL, MarkTreeScatter, Hit).color(0., 6., 126.).space(20., 2_990., 10., 435.),

    Preset::new("Woodblock Studio", HAND, Woodblock, Hit).amp(1.1, 155., 15., 98.).space(6., 1_350., 0., 326.),
    Preset::new("Slit Drum Low", HAND, SlitLow, Hit).color(0., -4., 100.),
    Preset::new("Slit Drum High", HAND, SlitHigh, Hit).color(0., 5., 103.),
    Preset::new("Frame Drum Open", HAND, Frame, Hit).amp(1., 330., 1., 97.).space(10., 1_690., 0., 360.),
    Preset::new("Frame Drum Muted", HAND, Frame, Damped).amp(1., 190., 7., 94.).space(8., 1_510., 0., 348.),
    Preset::new("Tambourine Strike", HAND, Tambourine, Hit).color(0., 4., 109.),
    Preset::new("Tambourine Roll", HAND, Tambourine, Roll).amp(9., 460., 0., 90.).space(10., 1_810., 0., 348.),
    Preset::new("Ocean Drum", HAND, Ocean, Hit).amp(27., 920., 0., 83.).color(0., -17., 120.).space(16., 3_060., 0., 452.),

    Preset::new("Sub Impact", FX, DeepBass, Hit).layer(Tam40, 32., -7.).color(-5., -53., 111.).space(23., 4_060., 0., 441.),
    Preset::new("Low Tom Downbeat", FX, LowTom, Hit).layer(ConcertBass, 40., -4.).amp(1., 480., 2., 91.).color(-2., -17., 118.).space(14., 2_260., 0., 360.),
    Preset::new("Taiko and Steel", FX, TaikoTwo, Hit).layer(Anvil, 31., -4.).color(-1., 9., 127.).space(19., 3_290., 0., 390.),
    Preset::new("Cinematic Drum Wall", FX, DeepBass, Hit).layer(TaikoOne, 52., 0.).color(-2., -9., 135.).space(33., 5_250., 0., 434.),
    Preset::new("Toms in the Distance", FX, HighTom, Roll).layer(LowTom, 55., -4.).roll(8.4, 3_500.).color(-1., -44., 140.).space(46., 6_230., 7., 517.),
    Preset::new("Bronze Downbeat", FX, Tam40, Hit).layer(ClashBright, 29., -4.).color(-4., -23., 138.).space(28., 4_410., 0., 446.),
    Preset::new("Gran Cassa Undertow", FX, BassRub, Hit).layer(Ocean, 41., -3.).amp(140., 1_620., 0., 83.).color(-3., -55., 134.).space(45., 6_720., 10., 604.),
    Preset::new("Reversed Gran Cassa", FX, ConcertBass, Reverse).layer(BassRub, 35., -5.).color(-1., -26., 117.).space(25., 4_080., 10., 566.),
    Preset::new("Reversed Piatti", FX, ClashBright, Reverse).color(0., -12., 134.).space(30., 4_230., 12., 501.),
    Preset::new("Reversed Timpani", FX, Timpani, Reverse).color(0., -14., 123.).space(24., 3_550., 9., 450.),
    Preset::new("Reversed Gong", FX, Gong, Reverse).layer(Tam28, 33., -5.).color(-1., -29., 142.).space(36., 5_480., 10., 480.),
    Preset::new("Bowed Metal Atmosphere", FX, Tam40, Alternate).layer(Brake, 42., -6.).amp(125., 1_780., 0., 82.).color(-1., -16., 147.).space(46., 7_600., 14., 588.),
    Preset::new("Hall of Bells", FX, BellTree, Hit).layer(MarkTreeScatter, 39., -4.).color(0., -8., 135.).space(44., 7_300., 19., 579.),
    Preset::new("Ocean and Wind Gong", FX, Ocean, Hit).layer(WindGong, 24., -7.).amp(95., 2_150., 0., 82.).color(-1., -33., 130.).space(42., 6_640., 13., 581.),
];
