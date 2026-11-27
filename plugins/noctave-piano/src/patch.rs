#[derive(Clone, Copy)]
pub struct Parameter {
    pub name: &'static str,
    pub unit: &'static str,
    min: f32,
    max: f32,
    pub steps: i32,
}

impl Parameter {
    pub fn plain(self, normalized: f32) -> f32 {
        let value = normalized.clamp(0.0, 1.0);
        self.min
            + if self.steps > 0 {
                (value * self.steps as f32).round() * (self.max - self.min) / self.steps as f32
            } else {
                value * (self.max - self.min)
            }
    }

    pub fn normalized(self, value: f32) -> f32 {
        ((value - self.min) / (self.max - self.min)).clamp(0.0, 1.0)
    }

    pub fn display(self, value: f32) -> String {
        let plain = self.plain(value);
        let digits = if self.unit == "dB" { 1 } else { 0 };
        format!("{plain:.digits$} {}", self.unit)
    }

    pub fn parse(self, text: &str) -> Option<f32> {
        let input = text.trim().to_ascii_lowercase();
        let unit = self.unit.to_ascii_lowercase();
        let (number, scale) = match input.strip_suffix(&unit) {
            Some(number) => (number, 1.0),
            None if unit == "ms" && input.ends_with('s') => (&input[..input.len() - 1], 1_000.0),
            None => (input.as_str(), 1.0),
        };
        let value = number.trim().replace(',', ".").parse::<f32>().ok()? * scale;
        value.is_finite().then(|| self.normalized(value))
    }
}

macro_rules! parameters {
    ($($id:ident: $name:literal, $unit:literal, $min:expr, $max:expr, $steps:expr);+ $(;)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[repr(usize)]
        pub enum P { $($id,)+ Count }
        pub const PARAMS: [Parameter; P::Count as usize] = [
            $(Parameter { name: $name, unit: $unit, min: $min, max: $max, steps: $steps },)+
        ];
    };
}

parameters! {
    Program: "Factory Preset", "", 0.0, (PRESETS.len() - 1) as f32, (PRESETS.len() - 1) as i32;
    Output: "Output", "dB", -36.0, 8.0, 0;
    Tone: "Brightness", "%", -100.0, 100.0, 0;
    Touch: "Touch", "%", -75.0, 75.0, 0;
    Width: "Stereo Width", "%", 0.0, 145.0, 0;
    Release: "Damper Release", "ms", 35.0, 2_000.0, 0;
    Hammer: "Key Release", "%", 0.0, 100.0, 0;
    Resonance: "String Resonance", "%", 0.0, 100.0, 0;
    PedalNoise: "Pedal Noise", "%", 0.0, 100.0, 0;
    Hall: "Room Mix", "%", 0.0, 85.0, 0;
    Size: "Room Size", "%", 0.0, 100.0, 0;
    Air: "Octave Halo", "%", 0.0, 100.0, 0;
    Attack: "Attack Fade", "ms", 0.0, 240.0, 0;
    BendRange: "Bend Range", "st", 1.0, 12.0, 11;
    Bend: "Pitch Bend", "%", -100.0, 100.0, 0;
    Wheel: "Mod Wheel", "%", 0.0, 100.0, 0;
    Pedal: "Sustain", "%", 0.0, 100.0, 0;
    Soft: "Soft Pedal", "%", 0.0, 100.0, 0;
}

pub const BEND_CENTER: f32 = 8192.0 / 16383.0;
pub const EDITABLE_END: usize = P::Bend as usize;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Patch(pub [f32; PARAMS.len()]);

impl Patch {
    pub fn plain(self, p: P) -> f32 {
        PARAMS[p as usize].plain(self.0[p as usize])
    }

    pub fn unit(self, p: P) -> f32 {
        self.0[p as usize]
    }

    pub fn from_program(program: usize) -> Self {
        let preset = &PRESETS[program];
        let mut patch = Self([0.0; PARAMS.len()]);
        patch.0[P::Program as usize] = PARAMS[P::Program as usize].normalized(program as f32);
        for (id, value) in preset.settings.into_iter().enumerate() {
            patch.0[id + 1] = PARAMS[id + 1].normalized(value);
        }
        patch.0[P::Bend as usize] = BEND_CENTER;
        patch
    }

    pub fn apply(&mut self, id: usize, value: f32) -> bool {
        let Some(parameter) = PARAMS.get(id).filter(|_| value.is_finite()) else {
            return false;
        };
        if id == P::Program as usize {
            let index = parameter.plain(value) as usize;
            let previous = parameter.plain(self.0[id]) as usize;
            if index != previous {
                let mut next = Self::from_program(index);
                next.0[EDITABLE_END..].copy_from_slice(&self.0[EDITABLE_END..]);
                *self = next;
            }
        } else {
            self.0[id] = if parameter.steps > 0 {
                parameter.normalized(parameter.plain(value))
            } else {
                value.clamp(0.0, 1.0)
            };
        }
        true
    }
}

pub struct Preset {
    pub name: &'static str,
    pub category: &'static str,
    settings: [f32; EDITABLE_END - 1],
}

const fn preset(
    name: &'static str,
    category: &'static str,
    settings: [f32; EDITABLE_END - 1],
) -> Preset {
    Preset {
        name,
        category,
        settings,
    }
}

const GRAND: &str = "Acoustic";
const SOFT: &str = "Intimate";
const MIX: &str = "Mix";
const AIR: &str = "Atmosphere";

// Output, brightness, touch, width, damper, key noise, strings, pedal noise,
// room mix, size, octave halo, attack, bend range.
#[rustfmt::skip]
pub const PRESETS: [Preset; 32] = [
    preset("Concert Grand",    GRAND, [-5.,   0.,   0., 100., 104., 57., 63., 36.,  3., 28.,  0.,   0., 2.]),
    preset("Recital Grand",    GRAND, [-6.,   7.,   0., 112., 120., 46., 68., 30., 16., 61.,  0.,   0., 2.]),
    preset("Studio Grand",     GRAND, [-4.,   3.,   7.,  93.,  90., 39., 52., 21.,  2., 17.,  0.,   0., 2.]),
    preset("Bright Grand",     GRAND, [-5.,  30.,  11., 112., 105., 52., 60., 31., 11., 34.,  0.,   0., 2.]),
    preset("Velvet Grand",     GRAND, [-4., -31., -14.,  95., 139., 49., 72., 26.,  9., 42.,  0.,   0., 2.]),
    preset("Dark Hall Grand",  GRAND, [-6., -37.,  -9., 116., 171., 35., 72., 18., 26., 78.,  0.,   0., 2.]),
    preset("Wide Grand",       GRAND, [-6.,   8.,   4., 140., 109., 40., 64., 26., 10., 49.,  0.,   0., 2.]),
    preset("Mono Grand",       GRAND, [-4.,  -4.,   1.,   0.,  91., 45., 56., 22.,  1., 17.,  0.,   0., 2.]),
    preset("Felt Sketch",       SOFT, [-4., -81., -45.,  92., 161., 67., 36., 25.,  6., 29.,  0.,   6., 2.]),
    preset("Sunday Keys",       SOFT, [-4., -46., -23.,  97., 145., 42., 44., 10., 12., 39.,  0.,   3., 2.]),
    preset("Room Four",         SOFT, [-5., -28., -16.,  81., 112., 53., 50., 38., 21., 36.,  0.,   0., 2.]),
    preset("Nocturne",          SOFT, [-6., -52., -20., 118., 214., 35., 73., 21., 19., 61.,  2.,   4., 2.]),
    preset("Warm Practice",     SOFT, [-4., -27., -30.,  66.,  92., 56., 35., 22.,  3., 18.,  0.,   0., 2.]),
    preset("Late Night",        SOFT, [-4., -64., -35.,  63., 127., 72., 49., 34.,  4., 23.,  0.,   3., 2.]),
    preset("Soft Hammers",      SOFT, [-3., -63., -50., 101., 157., 84., 69., 44., 10., 45.,  0.,   4., 2.]),
    preset("Intimate Chamber",  SOFT, [-6., -40., -18., 120., 176., 42., 64., 19., 24., 54.,  0.,   3., 2.]),
    preset("Modern Pop",         MIX, [-6.,  22.,  22., 128.,  96., 23., 41., 16.,  8., 33.,  0.,   0., 2.]),
    preset("Vocal Companion",    MIX, [-6., -18.,  -8., 125., 125., 18., 36.,  6.,  9., 39.,  0.,   0., 2.]),
    preset("Rock Grand",         MIX, [-5.,  58.,  37., 101.,  76., 28., 42., 15.,  2., 16.,  0.,   0., 2.]),
    preset("Stage Octaves",      MIX, [-7.,  38.,  16., 129., 118., 22., 48., 11., 11., 37., 26.,   0., 2.]),
    preset("Jazz Booth",         MIX, [-5.,  -9.,  -8., 106., 103., 49., 54., 25.,  7., 23.,  0.,   0., 2.]),
    preset("Cut Through",        MIX, [-6.,  79.,  46.,  87.,  58., 18., 30.,  7.,  1., 12.,  0.,   0., 2.]),
    preset("Tape Warmth",        MIX, [-4., -33.,  11.,  83., 141., 38., 48., 10., 10., 25.,  0.,   0., 2.]),
    preset("Tight Trio",         MIX, [-4.,   5.,  14.,  72.,  71., 46., 38., 15.,  3., 14.,  0.,   0., 2.]),
    preset("Piano Angel",        AIR, [-7., -23., -20., 135., 319., 17., 76.,  8., 47., 86., 52.,  13., 2.]),
    preset("Cathedral Grand",    AIR, [-8.,   7.,  -7., 130., 356., 28., 86., 18., 42., 94.,  9.,   1., 2.]),
    preset("Moonlight Veil",     AIR, [-6., -60., -34., 129., 397., 14., 82.,  8., 42., 83., 22.,  18., 2.]),
    preset("Glass Hymn",         AIR, [-8.,  33.,  -3., 142., 286.,  9., 76.,  5., 33., 77., 45.,   8., 2.]),
    preset("Cloud Keys",         AIR, [-6., -43., -33., 133., 568., 12., 72.,  5., 49., 92., 25.,  77., 2.]),
    preset("Celestial Octaves",  AIR, [-8.,  15.,  -6., 145., 431., 10., 68.,  8., 44., 81., 75.,  14., 2.]),
    preset("Rain Room",          AIR, [-7., -17., -19., 121., 267., 25., 75., 32., 38., 69., 17.,   5., 2.]),
    preset("Frozen Starlight",   AIR, [-8., -38., -17., 142., 624.,  9., 89.,  4., 59., 99., 60., 126., 2.]),
];
