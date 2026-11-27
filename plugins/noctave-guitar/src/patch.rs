#[derive(Clone, Copy)]
pub struct Parameter {
    pub name: &'static str,
    pub unit: &'static str,
    lo: f32,
    hi: f32,
    pub steps: i32,
    pub choices: &'static [&'static str],
}

impl Parameter {
    const fn continuous(name: &'static str, unit: &'static str, lo: f32, hi: f32) -> Self {
        Self {
            name,
            unit,
            lo,
            hi,
            steps: 0,
            choices: &[],
        }
    }

    const fn discrete(name: &'static str, choices: &'static [&'static str]) -> Self {
        let steps = choices.len() as i32 - 1;
        Self {
            choices,
            steps,
            ..Self::continuous(name, "", 0.0, steps as f32)
        }
    }

    pub fn plain(self, normalized: f32) -> f32 {
        let value = normalized.clamp(0.0, 1.0) * (self.hi - self.lo) + self.lo;
        if self.steps > 0 { value.round() } else { value }
    }

    pub fn normalized(self, plain: f32) -> f32 {
        ((plain - self.lo) / (self.hi - self.lo)).clamp(0.0, 1.0)
    }

    pub fn display(self, normalized: f32) -> String {
        let plain = self.plain(normalized);
        if self.choices.is_empty() {
            let digits = usize::from(self.unit == "dB");
            format!("{plain:.digits$} {}", self.unit)
        } else {
            self.choices[plain as usize].to_owned()
        }
    }

    pub fn parse(self, value: &str) -> Option<f32> {
        let input = value.trim().to_ascii_lowercase();
        if let Some(index) = self
            .choices
            .iter()
            .position(|choice| choice.eq_ignore_ascii_case(&input))
        {
            return Some(self.normalized(index as f32));
        }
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

const PICKUPS: &[&str] = &["Bridge", "Neck", "Double Track"];
const AMPS: &[&str] = &["Direct DI", "Clean", "Overdrive", "High Gain", "Fuzz"];
const TUNINGS: &[&str] = &["E Standard", "D Standard", "Drop D", "Drop C", "Drop B"];
const POSITIONS: &[&str] = &[
    "Open / Auto",
    "Fret 5 Focus",
    "Fret 9 Focus",
    "Fret 12 Focus",
];
const MODES: &[&str] = &[
    "Sustain",
    "Palm Mute",
    "Chug",
    "Dead Note",
    "Harmonic 3",
    "Harmonic 5",
    "Harmonic 7",
    "Harmonic 12",
];

macro_rules! parameters {
    ($($id:ident: $parameter:expr);+ $(;)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[repr(usize)]
        pub enum P { $($id,)+ Count }
        pub const PARAMS: [Parameter; P::Count as usize] = [$($parameter,)+];
    };
}

parameters! {
    Program: Parameter { steps: PRESETS.len() as i32 - 1, ..Parameter::continuous("Factory Preset", "", 0.0, (PRESETS.len() - 1) as f32) };
    Output: Parameter::continuous("Output", "dB", -30.0, 8.0);
    Mode: Parameter::discrete("Articulation", MODES);
    Tuning: Parameter::discrete("Tuning", TUNINGS);
    Position: Parameter::discrete("Fret Position", POSITIONS);
    Strum: Parameter::continuous("Strum", "ms", -24.0, 24.0);
    Pickup: Parameter::discrete("Pickup / Tracking", PICKUPS);
    Amp: Parameter::discrete("Amp", AMPS);
    Drive: Parameter::continuous("Drive", "%", 0.0, 100.0);
    Tone: Parameter::continuous("Tone", "%", -100.0, 100.0);
    Width: Parameter::continuous("Stereo Width", "%", 0.0, 100.0);
    Delay: Parameter::continuous("Echo", "%", 0.0, 65.0);
    Space: Parameter::continuous("Space", "%", 0.0, 100.0);
    Release: Parameter::continuous("Release", "ms", 10.0, 4_000.0);
    Bend: Parameter::continuous("Pitch Bend", "st", -2.0, 2.0);
    Wheel: Parameter::continuous("Mod Wheel", "%", 0.0, 100.0);
    Pedal: Parameter::continuous("Sustain Pedal", "%", 0.0, 100.0);
    SustainHold: Parameter::continuous("Sustain Hold", "ms", 0.0, 6_000.0);
    Legato: Parameter::discrete("Legato", &["Off", "Hammer / Pull"]);
}

pub const EDITABLE_END: usize = P::Bend as usize;
pub const BEND_CENTER: f32 = 8192.0 / 16383.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Patch(pub [f32; PARAMS.len()]);

impl Patch {
    pub fn plain(self, param: P) -> f32 {
        PARAMS[param as usize].plain(self.0[param as usize])
    }

    pub fn unit(self, param: P) -> f32 {
        self.0[param as usize]
    }

    pub fn from_program(index: usize) -> Self {
        let mut result = Self([0.0; PARAMS.len()]);
        result.0[0] = PARAMS[0].normalized(index as f32);
        for (id, value) in PRESETS[index].settings.into_iter().enumerate() {
            result.0[id + 1] = PARAMS[id + 1].normalized(value);
        }
        result.0[P::Bend as usize] = BEND_CENTER;
        result.0[P::Legato as usize] = f32::from(u8::from(PRESETS[index].category == "Lead"));
        result
    }

    pub fn apply(&mut self, id: usize, value: f32) -> bool {
        let Some(parameter) = PARAMS.get(id).filter(|_| value.is_finite()) else {
            return false;
        };
        if id == P::Program as usize {
            let index = parameter.plain(value) as usize;
            if index != self.plain(P::Program) as usize {
                let mut next = Self::from_program(index);
                let live = EDITABLE_END..P::SustainHold as usize;
                next.0[live.clone()].copy_from_slice(&self.0[live]);
                *self = next;
            }
        } else {
            self.0[id] = if parameter.steps == 0 {
                value.clamp(0.0, 1.0)
            } else {
                parameter.normalized(parameter.plain(value))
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

// Level, articulation, tuning, position, strum, pickup, amp, drive, tone,
// stereo spread, echo, space and release.
#[rustfmt::skip]
pub const PRESETS: [Preset; 18] = [
    preset("Studio Clean",     "Clean",    [-5., 0., 0., 0.,  0., 0., 1., 17.,  10.,  0.,  0.,  7.,  94.]),
    preset("Bridge DI",        "Direct",   [-3., 0., 0., 0.,  0., 0., 0.,  0.,   0.,  0.,  0.,  0.,  69.]),
    preset("Neck DI",          "Direct",   [-3., 0., 0., 0.,  0., 1., 0.,  0.,   0.,  0.,  0.,  0.,  73.]),
    preset("Twin Clean",       "Clean",    [-5., 0., 0., 0.,  4., 2., 1., 15.,  18., 79.,  0., 14., 128.]),
    preset("Velvet Neck",      "Clean",    [-4., 0., 0., 1.,  2., 1., 1., 11., -18.,  0.,  4., 15., 180.]),
    preset("Shoegaze Bloom",   "Shoegaze", [-7., 0., 2., 0.,  6., 2., 2., 33., -11., 96., 23., 75., 390.]),
    preset("Wall of Fuzz",     "Shoegaze", [-9., 0., 1., 0.,  5., 2., 4., 72.,  -9., 95., 14., 57., 315.]),
    preset("Glass Harmonics",  "Ambient",  [-7., 7., 0., 0.,  0., 1., 1.,  8.,   8.,  0., 28., 64., 470.]),
    preset("Harmonic Cascade", "Ambient",  [-7., 6., 0., 0., -5., 2., 1., 17.,  15., 93., 36., 73., 500.]),
    preset("Ethereal Fifth",   "Ambient",  [-7., 5., 0., 0.,  4., 2., 2., 25.,  -3., 72., 18., 69., 410.]),
    preset("Heavy Palm",       "Metal",    [-7., 1., 2., 0.,  0., 2., 3., 63.,  17., 96.,  0.,  4.,  47.]),
    preset("Tight Chug",       "Metal",    [-6., 2., 2., 0.,  0., 0., 3., 71.,  25.,  0.,  0.,  0.,  34.]),
    preset("Drop C Rhythm",    "Metal",    [-7., 0., 3., 0.,  0., 2., 3., 66.,   8., 98.,  0.,  5.,  53.]),
    preset("Drop B Chugs",     "Metal",    [-7., 2., 4., 0.,  0., 2., 3., 76.,  27., 95.,  0.,  0.,  34.]),
    preset("Dead Pick Groove", "Percussive",[-5., 3., 0., 0., -3., 0., 2., 29.,  16.,  0.,  0.,  8.,  18.]),
    preset("Edge of Breakup",  "Overdrive",[-6., 0., 0., 0.,  5., 0., 2., 23.,   5.,  0.,  7., 12., 105.]),
    preset("Singing Lead",     "Lead",     [-7., 0., 0., 3.,  0., 1., 3., 43.,  -7.,  0., 18., 21., 163.]),
    preset("Shimmer Node 3",   "Ambient",  [-8., 4., 0., 0.,  0., 2., 1., 13.,   0., 87., 22., 72., 443.]),
];
