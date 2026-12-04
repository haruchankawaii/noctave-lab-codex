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
    Hammer: "Key Release Noise", "%", 0.0, 100.0, 0;
    Resonance: "String Resonance", "%", 0.0, 100.0, 0;
    PedalNoise: "Pedal Noise", "%", 0.0, 100.0, 0;
    Hall: "Room Mix", "%", 0.0, 85.0, 0;
    Size: "Room Size", "%", 0.0, 100.0, 0;
    Air: "Octave Halo", "%", 0.0, 100.0, 0;
    Attack: "Attack Fade", "ms", 0.0, 240.0, 0;
    BendRange: "Bend Range", "st", 1.0, 12.0, 11;
    Bend: "Pitch Bend", "%", -100.0, 100.0, 0;
    Wheel: "Mod Wheel", "%", 0.0, 100.0, 0;
    Pedal: "Sustain Pedal", "%", 0.0, 100.0, 0;
    Soft: "Soft Pedal", "%", 0.0, 100.0, 0;
    SustainHold: "Sustain Hold", "ms", 0.0, 4_000.0, 0;
    MidiPedal: "MIDI Sustain Pedal", "%", 0.0, 100.0, 0;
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

    pub fn pedal(self) -> f32 {
        self.unit(P::Pedal).max(self.unit(P::MidiPedal))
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
                for parameter in [P::Bend, P::Wheel, P::Pedal, P::Soft, P::MidiPedal] {
                    next.0[parameter as usize] = self.unit(parameter);
                }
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
    preset("Concert Grand",    GRAND, [-5.,   0.,   0., 100., 104., 0., 63., 0.,  3., 28.,  0.,   0., 2.]),
    preset("Recital Grand",    GRAND, [-6.,   7.,   0., 112., 120., 0., 68., 0., 16., 61.,  0.,   0., 2.]),
    preset("Studio Grand",     GRAND, [-4.,   3.,   7.,  93.,  90., 0., 52., 0.,  2., 17.,  0.,   0., 2.]),
    preset("Bright Grand",     GRAND, [-5.,  30.,  11., 112., 105., 0., 60., 0., 11., 34.,  0.,   0., 2.]),
    preset("Velvet Grand",     GRAND, [-4., -31., -14.,  95., 139., 0., 72., 0.,  9., 42.,  0.,   0., 2.]),
    preset("Dark Hall Grand",  GRAND, [-6., -37.,  -9., 116., 171., 0., 72., 0., 26., 78.,  0.,   0., 2.]),
    preset("Wide Grand",       GRAND, [-6.,   8.,   4., 140., 109., 0., 64., 0., 10., 49.,  0.,   0., 2.]),
    preset("Mono Grand",       GRAND, [-4.,  -4.,   1.,   0.,  91., 0., 56., 0.,  1., 17.,  0.,   0., 2.]),
    preset("Felt Sketch",       SOFT, [-4., -81., -45.,  92., 161., 0., 36., 0.,  6., 29.,  0.,   6., 2.]),
    preset("Sunday Keys",       SOFT, [-4., -46., -23.,  97., 145., 0., 44., 0., 12., 39.,  0.,   3., 2.]),
    preset("Room Four",         SOFT, [-5., -28., -16.,  81., 112., 0., 50., 0., 21., 36.,  0.,   0., 2.]),
    preset("Nocturne",          SOFT, [-6., -52., -20., 118., 214., 0., 73., 0., 19., 61.,  2.,   4., 2.]),
    preset("Warm Practice",     SOFT, [-4., -27., -30.,  66.,  92., 0., 35., 0.,  3., 18.,  0.,   0., 2.]),
    preset("Late Night",        SOFT, [-4., -64., -35.,  63., 127., 0., 49., 0.,  4., 23.,  0.,   3., 2.]),
    preset("Soft Hammers",      SOFT, [-3., -63., -50., 101., 157., 0., 69., 0., 10., 45.,  0.,   4., 2.]),
    preset("Intimate Chamber",  SOFT, [-6., -40., -18., 120., 176., 0., 64., 0., 24., 54.,  0.,   3., 2.]),
    preset("Modern Pop",         MIX, [-6.,  22.,  22., 128.,  96., 0., 41., 0.,  8., 33.,  0.,   0., 2.]),
    preset("Vocal Companion",    MIX, [-6., -18.,  -8., 125., 125., 0., 36.,  0.,  9., 39.,  0.,   0., 2.]),
    preset("Rock Grand",         MIX, [-5.,  58.,  37., 101.,  76., 0., 42., 0.,  2., 16.,  0.,   0., 2.]),
    preset("Stage Octaves",      MIX, [-7.,  38.,  16., 129., 118., 0., 48., 0., 11., 37., 26.,   0., 2.]),
    preset("Jazz Booth",         MIX, [-5.,  -9.,  -8., 106., 103., 0., 54., 0.,  7., 23.,  0.,   0., 2.]),
    preset("Cut Through",        MIX, [-6.,  79.,  46.,  87.,  58., 0., 30.,  0.,  1., 12.,  0.,   0., 2.]),
    preset("Tape Warmth",        MIX, [-4., -33.,  11.,  83., 141., 0., 48., 0., 10., 25.,  0.,   0., 2.]),
    preset("Tight Trio",         MIX, [-4.,   5.,  14.,  72.,  71., 0., 38., 0.,  3., 14.,  0.,   0., 2.]),
    preset("Piano Angel",        AIR, [-7., -23., -20., 135., 319., 0., 76.,  0., 47., 86., 52.,  13., 2.]),
    preset("Cathedral Grand",    AIR, [-8.,   7.,  -7., 130., 356., 0., 86., 0., 42., 94.,  9.,   1., 2.]),
    preset("Moonlight Veil",     AIR, [-6., -60., -34., 129., 397., 0., 82.,  0., 42., 83., 22.,  18., 2.]),
    preset("Glass Hymn",         AIR, [-8.,  33.,  -3., 142., 286.,  0., 76.,  0., 33., 77., 45.,   8., 2.]),
    preset("Cloud Keys",         AIR, [-6., -43., -33., 133., 568., 0., 72.,  0., 49., 92., 25.,  77., 2.]),
    preset("Celestial Octaves",  AIR, [-8.,  15.,  -6., 145., 431., 0., 68.,  0., 44., 81., 75.,  14., 2.]),
    preset("Rain Room",          AIR, [-7., -17., -19., 121., 267., 0., 75., 0., 38., 69., 17.,   5., 2.]),
    preset("Frozen Starlight",   AIR, [-8., -38., -17., 142., 624.,  0., 89.,  0., 59., 99., 60., 126., 2.]),
];
