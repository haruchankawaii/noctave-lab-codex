use crate::parameter::Parameter;

macro_rules! sounds {
    ($($id:ident => $name:literal);+ $(;)?) => {
        #[derive(Clone, Copy)]
        #[repr(u8)]
        enum Sound { $($id),+ }
        pub const SOUNDS: &[&str] = &[$($name),+];
    };
}

sounds! {
    Off => "Off";
    Celesta => "Mustel Celesta";
    Kalimba => "Studio Kalimba";
    Kenya => "Kenya Kalimba";
    Tanzania => "Tanzania Kalimba";
    Nyamaropa => "Mbira Nyamaropa";
    Mavembe => "Mbira Mavembe";
    Nyunga => "Nyunga Nyunga";
    SoftVibes => "Soft Vibraphone";
    HardVibes => "Hard Vibraphone";
    BowedVibes => "Vibes (Bowed)";
    Marimba => "Marimba";
    Xylo => "Xylophone";
    Balafon => "Balafon";
    Glock => "Glockenspiel";
    Tubular => "Tubular Bells";
    Chimes => "Hand Chimes";
    Triangle => "Open Triangle";
    Mute => "Muted Triangle";
    HandBells => "Nepalese Bells";
    Cymbals => "Finger Cymbals";
    BellTree => "Bell Tree";
    Agogo => "Agogo";
    SingingGlass => "Singing Glass";
    WaterGlass => "Water Glass";
    ConcertHarp => "Concert Harp";
    FolkHarp => "Folk Harp";
    DanTranh => "Dan Tranh";
    BowedPsaltery => "Bowed Psaltery";
    PluckedPsaltery => "Plucked Psaltery";
    Hang => "Hang (D minor)";
    Pianet => "Pianet T";
    Wurli => "Wurlitzer EP200";
    Cp80 => "CP80 Grand";
    Fm => "FM Electric Piano";
    Clavi => "FM Clavisynth";
    Harpsichord => "Lute Harpsichord";
}

pub const BEND_CENTER: f32 = 8192.0 / 16383.0;
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub enum Playback {
    Natural,
    Chromatic,
    Reverse,
}

impl Playback {
    pub fn from_plain(value: f32) -> Self {
        match value as usize {
            1 => Self::Chromatic,
            2 => Self::Reverse,
            _ => Self::Natural,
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
    Output: Parameter::continuous("Output", "dB", -30.0, 4.0);
    A: Parameter::discrete("Layer A", SOUNDS);
    B: Parameter::discrete("Layer B", SOUNDS);
    Mix: Parameter::continuous("Layer B Mix", "%", 0.0, 100.0);
    Shift: Parameter::continuous("Layer B Pitch", "st", -24.0, 24.0);
    Mode: Parameter::discrete("Playback", &["Natural", "Chromatic", "Reverse"]);
    Attack: Parameter::continuous("Attack", "ms", 0.25, 2_000.0);
    Hold: Parameter::continuous("Sustain Hold", "ms", 0.0, 6_000.0);
    Release: Parameter::continuous("Release", "ms", 12.0, 8_000.0);
    Tone: Parameter::continuous("Tone", "%", -100.0, 100.0);
    Width: Parameter::continuous("Stereo Width", "%", 0.0, 150.0);
    Bloom: Parameter::continuous("Layer B Bloom", "ms", 0.0, 2_400.0);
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
        let mut patch = [0.0; PARAMS.len()];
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

impl Preset {
    const fn new(name: &'static str, category: &'static str, sound: Sound) -> Self {
        let mut preset = Self {
            name,
            category,
            values: [0.; EDITABLE_END - 1],
        };
        preset.set(P::A, sound as u8 as f32);
        preset.set(P::B, Sound::Off as u8 as f32);
        preset.set(P::Output, -8.5);
        preset.set(P::BendRange, 2.);
        preset
            .amp(0.7, 0., 220.)
            .color(0., 100.)
            .space(0., 1550., 0., 410.)
    }

    const fn set(&mut self, parameter: P, value: f32) {
        self.values[parameter as usize - 1] = value;
    }

    const fn layer(mut self, sound: Sound, mix: f32, shift: f32, bloom: f32) -> Self {
        self.set(P::B, sound as u8 as f32);
        self.set(P::Mix, mix);
        self.set(P::Shift, shift);
        self.set(P::Bloom, bloom);
        self
    }

    const fn amp(mut self, attack: f32, hold: f32, release: f32) -> Self {
        self.set(P::Attack, attack);
        self.set(P::Hold, hold);
        self.set(P::Release, release);
        self
    }

    const fn space(mut self, reverb: f32, decay: f32, echo: f32, time: f32) -> Self {
        self.set(P::Room, reverb);
        self.set(P::Decay, decay);
        self.set(P::Echo, echo);
        self.set(P::Time, time);
        self
    }

    const fn color(mut self, tone: f32, width: f32) -> Self {
        self.set(P::Tone, tone);
        self.set(P::Width, width);
        self
    }

    const fn mode(mut self, mode: Playback) -> Self {
        self.set(P::Mode, mode as usize as f32);
        self
    }
}

use Sound::*;

const AMBIENT: &str = "Ambient";
const BELLS: &str = "Bells & Metals";
const MALLETS: &str = "Mallets";
const PLUCKS: &str = "Plucked";
const KEYS: &str = "Electric Keys";
const RHYTHM: &str = "Percussion";
const REVERSE: &str = "Reverse";

#[rustfmt::skip]
pub const PRESETS: &[Preset] = &[
    Preset::new("Celestial", AMBIENT, Celesta).layer(BowedVibes, 58., 12., 510.).amp(1.4, 370., 3300.).color(-14., 131.).space(54., 8000., 17., 475.),
    Preset::new("Mustel Celesta", BELLS, Celesta).amp(0.55, 0., 310.),
    Preset::new("Studio Kalimba", PLUCKS, Kalimba).amp(0.6, 0., 190.),
    Preset::new("Triangle Open", RHYTHM, Triangle).amp(0.25, 510., 460.),
    Preset::new("Airborne Lullaby", AMBIENT, FolkHarp).layer(SingingGlass, 46., 12., 640.).amp(2., 560., 3100.).color(-25., 140.).space(48., 6900., 15., 520.),
    Preset::new("Glass Cathedral", AMBIENT, SingingGlass).layer(Tubular, 24., -12., 0.).amp(58., 350., 4100.).color(-29., 125.).space(65., 9750., 13., 710.),
    Preset::new("Soft Vibraphone", MALLETS, SoftVibes).amp(0.5, 0., 390.),
    Preset::new("D Minor Handpan", MALLETS, Hang).amp(0.55, 180., 690.),
    Preset::new("Nightwater", AMBIENT, WaterGlass).layer(Cp80, 46., -12., 190.).amp(4., 280., 1400.).color(-32., 121.).space(40., 4800., 23., 430.),
    Preset::new("Kenya Kalimba", PLUCKS, Kenya).amp(0.7, 0., 175.),
    Preset::new("Tanzania Kalimba", PLUCKS, Tanzania).amp(0.7, 0., 160.),
    Preset::new("Mbira Nyamaropa", PLUCKS, Nyamaropa).amp(0.65, 0., 255.),
    Preset::new("Mbira Mavembe", PLUCKS, Mavembe).amp(0.65, 0., 200.),
    Preset::new("Nyunga Nyunga", PLUCKS, Nyunga).amp(0.65, 0., 200.),
    Preset::new("Hard Vibraphone", MALLETS, HardVibes).amp(0.5, 0., 300.),
    Preset::new("Bowed Vibraphone", AMBIENT, BowedVibes).amp(16., 0., 850.),
    Preset::new("Concert Marimba", MALLETS, Marimba).amp(0.5, 0., 170.),
    Preset::new("Rosewood Xylophone", MALLETS, Xylo).amp(0.45, 0., 115.),
    Preset::new("Balafon", MALLETS, Balafon).amp(0.5, 0., 135.),
    Preset::new("Concert Glockenspiel", BELLS, Glock).amp(0.5, 0., 365.),
    Preset::new("Orchestral Chimes", BELLS, Tubular).amp(0.6, 150., 620.),
    Preset::new("Hand Chimes", BELLS, Chimes).amp(0.65, 160., 570.),
    Preset::new("Triangle Muted", RHYTHM, Mute).amp(0.25, 65., 140.),
    Preset::new("Nepalese Hand Bells", BELLS, HandBells).amp(0.4, 210., 430.),
    Preset::new("Finger Cymbals", RHYTHM, Cymbals).amp(0.25, 370., 610.),
    Preset::new("Bell Tree", RHYTHM, BellTree).amp(0.4, 240., 480.),
    Preset::new("Agogo", RHYTHM, Agogo).amp(0.3, 80., 170.),
    Preset::new("Singing Glass", AMBIENT, SingingGlass).amp(18., 0., 800.),
    Preset::new("Water Glass", BELLS, WaterGlass).amp(0.8, 0., 360.),
    Preset::new("Concert Harp", PLUCKS, ConcertHarp).amp(0.65, 40., 350.),
    Preset::new("Folk Harp", PLUCKS, FolkHarp).amp(0.65, 30., 300.),
    Preset::new("Dan Tranh", PLUCKS, DanTranh).amp(0.55, 30., 275.),
    Preset::new("Bowed Psaltery", AMBIENT, BowedPsaltery).amp(11., 0., 910.),
    Preset::new("Plucked Psaltery", PLUCKS, PluckedPsaltery).amp(0.6, 0., 300.),
    Preset::new("Pianet T", KEYS, Pianet).amp(0.65, 0., 230.),
    Preset::new("Wurlitzer EP200", KEYS, Wurli).amp(0.58, 0., 230.),
    Preset::new("CP80 Electric Grand", KEYS, Cp80).amp(0.55, 0., 420.),
    Preset::new("FM Electric Piano", KEYS, Fm).amp(0.58, 0., 290.),
    Preset::new("FM Clavisynth", KEYS, Clavi).amp(0.5, 0., 155.),
    Preset::new("Lute Harpsichord", PLUCKS, Harpsichord).amp(0.55, 0., 180.),
    Preset::new("Clockwork Lullaby", BELLS, Celesta).layer(Kalimba, 28., 12., 0.).amp(0.5, 22., 460.).color(-28., 75.).space(17., 1750., 8., 175.),
    Preset::new("Porcelain Tines", PLUCKS, Tanzania).layer(WaterGlass, 24., 12., 14.).amp(0.8, 25., 480.).color(9., 114.).space(29., 3420., 12., 280.),
    Preset::new("Rain on Brass", RHYTHM, Mute).layer(Chimes, 34., 0., 80.).amp(0.55, 55., 500.).color(16., 133.).space(33., 4900., 36., 230.),
    Preset::new("Granite Pulse", MALLETS, Marimba).layer(Mavembe, 32., -12., 0.).amp(0.85, 0., 260.).color(-42., 107.).space(16., 2000., 27., 305.),
    Preset::new("Footsteps in Amber", MALLETS, Balafon).layer(Nyunga, 40., 0., 12.).amp(2.6, 0., 285.).color(-37., 100.).space(20., 2150., 17., 156.),
    Preset::new("Underwater Waltz", AMBIENT, Wurli).layer(BowedPsaltery, 39., 12., 850.).amp(27., 530., 2820.).color(-69., 121.).space(46., 6000., 25., 810.),
    Preset::new("Quiet Constellation", AMBIENT, SoftVibes).layer(Celesta, 23., 12., 46.).amp(19., 60., 1840.).color(-31., 133.).space(48., 6750., 22., 590.),
    Preset::new("Opal Wind", AMBIENT, BowedPsaltery).layer(SingingGlass, 57., 7., 390.).amp(305., 790., 4300.).color(-48., 140.).space(55., 8600., 20., 946.),
    Preset::new("Far Shore", AMBIENT, Hang).layer(ConcertHarp, 35., 0., 65.).amp(2., 320., 1800.).color(-18., 126.).space(43., 6100., 28., 565.).mode(Playback::Chromatic),
    Preset::new("Wire Garden", PLUCKS, DanTranh).layer(PluckedPsaltery, 38., 12., 0.).amp(0.65, 0., 310.).color(13., 117.).space(26., 3090., 11., 264.),
    Preset::new("Saffron Arpeggio", PLUCKS, Harpsichord).layer(Kenya, 29., 12., 18.).amp(0.65, 0., 240.).color(-10., 106.).space(16., 2650., 42., 245.),
    Preset::new("Woven Harp", PLUCKS, ConcertHarp).layer(DanTranh, 34., 0., 17.).amp(1.6, 85., 740.).color(-17., 124.).space(28., 3720., 12., 356.),
    Preset::new("Needles of Frost", BELLS, Glock).layer(Mute, 19., 0., 0.).amp(0.5, 25., 510.).color(26., 116.).space(32., 4530., 22., 390.).mode(Playback::Chromatic),
    Preset::new("Chapel at Dawn", BELLS, Tubular).layer(HandBells, 27., 0., 0.).amp(2., 380., 2680.).color(-27., 139.).space(51., 8500., 8., 706.),
    Preset::new("Golden Dust", BELLS, BellTree).layer(Cymbals, 36., -5., 113.).amp(1.3, 285., 800.).color(16., 138.).space(36., 5810., 21., 440.).mode(Playback::Chromatic),
    Preset::new("Tin Satellites", RHYTHM, Agogo).layer(Clavi, 22., -12., 0.).amp(0.5, 30., 190.).color(-5., 122.).space(24., 2800., 34., 186.),
    Preset::new("Sundial", BELLS, Chimes).layer(HardVibes, 41., -12., 27.).amp(1.45, 80., 780.).color(13., 129.).space(34., 4550., 14., 331.),
    Preset::new("Bedroom Tape", KEYS, Pianet).layer(Cp80, 32., 0., 0.).amp(1.1, 0., 560.).color(-58., 82.).space(23., 2280., 16., 298.),
    Preset::new("Neon Afterglow", KEYS, Fm).layer(SoftVibes, 23., 12., 107.).amp(6.5, 130., 1150.).color(19., 130.).space(34., 4650., 23., 372.),
    Preset::new("Wallpaper Interlude", KEYS, Wurli).layer(Harpsichord, 17., 12., 0.).amp(0.9, 0., 445.).color(-37., 102.).space(19., 2750., 12., 210.),
    Preset::new("Radio Observatory", KEYS, Clavi).layer(WaterGlass, 31., 12., 30.).amp(1.4, 0., 510.).color(7., 124.).space(31., 4050., 33., 317.),
    Preset::new("Blue Room Grand", KEYS, Cp80).layer(Fm, 22., 0., 65.).amp(3.6, 160., 1150.).color(-33., 133.).space(35., 4940., 7., 487.),
    Preset::new("Swallowed Starlight", REVERSE, Celesta).layer(SingingGlass, 36., 12., 410.).amp(25., 940., 2200.).color(-30., 139.).space(49., 7400., 14., 562.).mode(Playback::Reverse),
    Preset::new("Mirror Harp", REVERSE, ConcertHarp).layer(BowedVibes, 49., 0., 250.).amp(48., 1090., 2900.).color(-16., 138.).space(39., 6900., 10., 712.).mode(Playback::Reverse),
    Preset::new("Backwards Lantern", REVERSE, HandBells).layer(WaterGlass, 27., -12., 135.).amp(15., 990., 1500.).color(-4., 126.).space(48., 7810., 16., 397.).mode(Playback::Reverse),
    Preset::new("Tide in the Attic", REVERSE, DanTranh).layer(Pianet, 37., 0., 280.).amp(85., 1140., 1900.).color(-28., 140.).space(44., 7200., 22., 639.).mode(Playback::Reverse),
    Preset::new("Woodsmoke", MALLETS, Xylo).layer(Nyamaropa, 30., -12., 9.).amp(0.6, 15., 305.).color(-42., 113.).space(25., 3440., 15., 288.),
    Preset::new("Halo Kalimba", PLUCKS, Kalimba).layer(BowedVibes, 34., 0., 445.).amp(1.35, 170., 2440.).color(-20., 135.).space(49., 7500., 18., 555.),
    Preset::new("Miniature Orchestra", MALLETS, Marimba).layer(HardVibes, 37., 12., 0.).amp(0.85, 45., 425.).color(2., 118.).space(19., 2715., 7., 188.),
    Preset::new("Low Lanterns", AMBIENT, BowedVibes).layer(SingingGlass, 41., 0., 750.).amp(535., 660., 4400.).color(-53., 136.).space(60., 9900., 10., 731.),
    Preset::new("Brittle Comet", BELLS, Triangle).layer(Celesta, 60., 0., 0.).amp(0.5, 115., 840.).color(-16., 130.).space(43., 6335., 21., 312.).mode(Playback::Chromatic),
    Preset::new("After the Storm", AMBIENT, PluckedPsaltery).layer(Tubular, 23., -12., 115.).amp(9., 320., 2340.).color(-47., 132.).space(52., 8020., 31., 848.),
];
