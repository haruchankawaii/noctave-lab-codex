#[derive(Clone, Copy)]
pub(crate) enum Scale {
    Linear(f32, f32),
    Log(f32, f32),
    Steps(i32, i32),
    List(&'static [&'static str]),
}

pub(crate) struct Param {
    pub name: &'static str,
    pub unit: &'static str,
    pub scale: Scale,
    initial: f32,
}

const WAVE_NAMES: &[&str] = &[
    "Core", "Hollow", "Vowel", "Alloy", "Air", "Stack", "Reed", "Shards",
];
const WARPS: &[&str] = &["Off", "Phase Bend", "Cross FM", "Ring"];
const FILTERS: &[&str] = &["Low-pass", "Band-pass", "High-pass", "Notch"];
const SUB_SHAPES: &[&str] = &["Sine", "Triangle", "Pulse"];
const TONE_SHAPES: &[&str] = &["Off", "Formant", "Glass", "Resonant"];
pub(crate) const EDITIONS: [&str; 4] = ["Original", "Dusk", "Wide", "Flux"];
const SHAPES: &[&str] = &[
    "Sine",
    "Triangle",
    "Ramp Up",
    "Ramp Down",
    "Pulse",
    "Stepped",
];
pub(crate) const CLOCK: &[&str] = &["Free", "1/16", "1/8", "1/4", "1/2", "1 Bar", "2 Bars"];
pub(crate) const SOURCES: &[&str] = &[
    "Off",
    "Mod Env",
    "LFO 1",
    "LFO 2",
    "Velocity",
    "Mod Wheel",
    "Macro 1",
    "Macro 2",
];
pub(crate) const TARGETS: &[&str] = &[
    "Cutoff",
    "OSC A Morph",
    "OSC B Morph",
    "Warp",
    "Pitch",
    "Pan",
    "Level",
];

// These IDs and their normalized scales are part of saved VST3 projects.
macro_rules! parameters {
    ($($id:ident => ($name:literal, $unit:literal, $scale:expr, $default:expr)),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[repr(usize)]
        pub(crate) enum P { $($id,)+ Count }
        pub(crate) const PARAMS: [Param; P::Count as usize] = [
            $(Param { name: $name, unit: $unit, scale: $scale, initial: $default },)+
        ];
    };
}

use Scale::{Linear, List, Log, Steps};
parameters! {
    Program => ("Legacy Factory Preset", "", Steps(0, 255), 0.0),
    TableA => ("A Wavetable", "", List(WAVE_NAMES), 0.0),
    MorphA => ("A Position", "%", Linear(0.0, 100.0), 36.0),
    LevelA => ("A Level", "%", Linear(0.0, 100.0), 82.0),
    SemiA => ("A Semitones", "st", Steps(-24, 24), 0.0),
    FineA => ("A Fine", "ct", Linear(-50.0, 50.0), 0.0),
    TableB => ("B Wavetable", "", List(WAVE_NAMES), 1.0),
    MorphB => ("B Position", "%", Linear(0.0, 100.0), 24.0),
    LevelB => ("B Level", "%", Linear(0.0, 100.0), 38.0),
    SemiB => ("B Semitones", "st", Steps(-24, 24), 0.0),
    FineB => ("B Fine", "ct", Linear(-50.0, 50.0), 4.0),
    Unison => ("Unison Voices", "", Steps(1, 7), 3.0),
    Detune => ("Unison Detune", "ct", Linear(0.0, 60.0), 13.0),
    Width => ("Stereo Spread", "%", Linear(0.0, 100.0), 66.0),
    Sub => ("Sub Level", "%", Linear(0.0, 100.0), 20.0),
    Noise => ("Noise", "%", Linear(0.0, 100.0), 2.0),
    Warp => ("Warp Mode", "", List(WARPS), 0.0),
    WarpAmount => ("Warp Amount", "%", Linear(0.0, 100.0), 0.0),
    Filter => ("Filter Mode", "", List(FILTERS), 0.0),
    Cutoff => ("Cutoff", "Hz", Log(30.0, 19_000.0), 6_000.0),
    Resonance => ("Resonance", "%", Linear(0.0, 100.0), 13.0),
    FilterDrive => ("Filter Drive", "dB", Linear(0.0, 18.0), 0.0),
    Attack => ("Amp Attack", "ms", Log(1.0, 8_000.0), 12.0),
    Decay => ("Amp Decay", "ms", Log(6.0, 8_000.0), 550.0),
    Sustain => ("Amp Sustain", "%", Linear(0.0, 100.0), 77.0),
    Release => ("Amp Release", "ms", Log(7.0, 9_000.0), 420.0),
    ModAttack => ("Mod Attack", "ms", Log(1.0, 8_000.0), 4.0),
    ModDecay => ("Mod Decay", "ms", Log(6.0, 8_000.0), 460.0),
    ModSustain => ("Mod Sustain", "%", Linear(0.0, 100.0), 36.0),
    ModRelease => ("Mod Release", "ms", Log(7.0, 9_000.0), 390.0),
    Lfo1Rate => ("LFO 1 Rate", "Hz", Log(0.035, 30.0), 1.0),
    Lfo1Shape => ("LFO 1 Shape", "", List(SHAPES), 0.0),
    Lfo1Clock => ("LFO 1 Clock", "", List(CLOCK), 0.0),
    Lfo2Rate => ("LFO 2 Rate", "Hz", Log(0.035, 30.0), 0.27),
    Lfo2Shape => ("LFO 2 Shape", "", List(SHAPES), 1.0),
    Lfo2Clock => ("LFO 2 Clock", "", List(CLOCK), 0.0),
    Macro1 => ("Macro 1", "%", Linear(0.0, 100.0), 0.0),
    Macro2 => ("Macro 2", "%", Linear(0.0, 100.0), 0.0),
    Src1 => ("Route 1 Source", "", List(SOURCES), 1.0),
    Dst1 => ("Route 1 Target", "", List(TARGETS), 0.0),
    Mod1 => ("Route 1 Depth", "%", Linear(-100.0, 100.0), 18.0),
    Src2 => ("Route 2 Source", "", List(SOURCES), 2.0),
    Dst2 => ("Route 2 Target", "", List(TARGETS), 1.0),
    Mod2 => ("Route 2 Depth", "%", Linear(-100.0, 100.0), 8.0),
    Src3 => ("Route 3 Source", "", List(SOURCES), 6.0),
    Dst3 => ("Route 3 Target", "", List(TARGETS), 0.0),
    Mod3 => ("Route 3 Depth", "%", Linear(-100.0, 100.0), 33.0),
    Src4 => ("Route 4 Source", "", List(SOURCES), 7.0),
    Dst4 => ("Route 4 Target", "", List(TARGETS), 2.0),
    Mod4 => ("Route 4 Depth", "%", Linear(-100.0, 100.0), 46.0),
    Chorus => ("Chorus Mix", "%", Linear(0.0, 100.0), 9.0),
    Delay => ("Delay Mix", "%", Linear(0.0, 100.0), 5.0),
    DelayTime => ("Delay Division", "", List(&["1/16", "1/8", "Dotted 1/8", "1/4", "1/2"]), 2.0),
    Feedback => ("Delay Feedback", "%", Linear(0.0, 75.0), 27.0),
    Space => ("Reverb Mix", "%", Linear(0.0, 100.0), 9.0),
    Room => ("Room Size", "%", Linear(0.0, 100.0), 40.0),
    Output => ("Output", "dB", Linear(-36.0, 6.0), -6.0),
    Bend => ("Pitch Bend", "st", Linear(-2.0, 2.0), 0.0),
    Wheel => ("Mod Wheel", "%", Linear(0.0, 100.0), 0.0),
    Pedal => ("Sustain Pedal", "", List(&["Off", "On"]), 0.0),
    Preset => ("Factory Preset", "", Steps(0, (crate::presets::COUNT - 1) as i32), 0.0),
    Edition => ("Preset Edition", "", List(&EDITIONS), 0.0),
    PhaseRandom => ("Random Phase", "%", Linear(0.0, 100.0), 100.0),
    PulseWarp => ("A Pulse Warp", "%", Linear(-100.0, 100.0), 0.0),
    SubShape => ("Sub Shape", "", List(SUB_SHAPES), 0.0),
    ToneShape => ("Tone Shape", "", List(TONE_SHAPES), 0.0),
    ToneCenter => ("Tone Center", "Hz", Log(180.0, 8_000.0), 1_300.0),
    ToneMix => ("Tone Mix", "%", Linear(0.0, 100.0), 0.0),
    KeyTrack => ("Filter Key Track", "%", Linear(-100.0, 100.0), 0.0),
    FilterEnvelope => ("Filter Envelope", "st", Linear(-48.0, 48.0), 0.0),
    PitchEnvelope => ("Pitch Envelope", "st", Linear(-48.0, 48.0), 0.0),
    StereoWidth => ("Output Width", "%", Linear(0.0, 160.0), 100.0),
    BassMono => ("Bass Mono", "Hz", Linear(0.0, 360.0), 0.0),
    ReverbDamping => ("Reverb Damping", "%", Linear(0.0, 100.0), 0.0),
    ReverbDiffusion => ("Reverb Diffusion", "%", Linear(0.0, 100.0), 0.0),
}

pub(crate) const ROUTES: [[P; 3]; 4] = [
    [P::Src1, P::Dst1, P::Mod1],
    [P::Src2, P::Dst2, P::Mod2],
    [P::Src3, P::Dst3, P::Mod3],
    [P::Src4, P::Dst4, P::Mod4],
];

impl Param {
    pub fn steps(&self) -> i32 {
        match self.scale {
            Steps(lo, hi) => hi - lo,
            List(values) => values.len() as i32 - 1,
            _ => 0,
        }
    }

    pub fn plain(&self, normalized: f32) -> f32 {
        let n = normalized.clamp(0.0, 1.0);
        match self.scale {
            Linear(lo, hi) => lo + (hi - lo) * n,
            Log(lo, hi) => lo * (hi / lo).powf(n),
            Steps(lo, hi) => lo as f32 + ((hi - lo) as f32 * n).round(),
            List(values) => ((values.len() - 1) as f32 * n).round(),
        }
    }

    pub fn normalized(&self, value: f32) -> f32 {
        match self.scale {
            Linear(lo, hi) => ((value - lo) / (hi - lo)).clamp(0.0, 1.0),
            Log(lo, hi) => (value.clamp(lo, hi) / lo).ln() / (hi / lo).ln(),
            Steps(lo, hi) => ((value.round() - lo as f32) / (hi - lo) as f32).clamp(0.0, 1.0),
            List(values) => (value.round() / (values.len() - 1) as f32).clamp(0.0, 1.0),
        }
    }

    pub fn display(&self, normalized: f32) -> String {
        let value = self.plain(normalized);
        if let List(values) = self.scale {
            return values[value as usize].into();
        }
        let text = if self.steps() > 0 || value.abs() >= 1000.0 {
            format!("{value:.0}")
        } else {
            format!("{value:.2}")
                .trim_end_matches('0')
                .trim_end_matches('.')
                .to_owned()
        };
        if self.unit.is_empty() {
            text
        } else {
            format!("{text} {}", self.unit)
        }
    }

    pub fn parse(&self, text: &str) -> Option<f32> {
        let text = text.trim();
        if let List(values) = self.scale {
            return values
                .iter()
                .position(|label| label.eq_ignore_ascii_case(text))
                .map(|index| self.normalized(index as f32));
        }
        let text = text.to_ascii_lowercase();
        let unit = self.unit.to_ascii_lowercase();
        let clean = text.strip_suffix(&unit).unwrap_or(&text).trim();
        let number = if self.unit == "Hz" && clean.ends_with('k') {
            clean
                .trim_end_matches('k')
                .trim_end()
                .replace(',', ".")
                .parse::<f32>()
                .ok()?
                * 1_000.0
        } else if self.unit == "ms" && text.strip_suffix("ms").is_none() && clean.ends_with('s') {
            clean.trim_end_matches('s').trim_end().replace(',', ".").parse::<f32>().ok()? * 1_000.0
        } else {
            clean.replace(',', ".").parse::<f32>().ok()?
        };
        number.is_finite().then(|| self.normalized(number))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Patch(pub [f32; PARAMS.len()]);

impl Patch {
    pub fn defaults() -> Self {
        Self(std::array::from_fn(|i| {
            PARAMS[i].normalized(PARAMS[i].initial)
        }))
    }

    pub fn set(&mut self, param: P, value: f32) {
        self.0[param as usize] = PARAMS[param as usize].normalized(value);
    }

    pub fn set_many(&mut self, changes: &[(P, f32)]) {
        for &(param, value) in changes {
            self.set(param, value);
        }
    }

    pub fn get(self, param: P) -> f32 {
        PARAMS[param as usize].plain(self.0[param as usize])
    }

    pub fn unit(self, param: P) -> f32 {
        self.0[param as usize]
    }

    pub fn set_normalized(&mut self, id: usize, value: f32) -> bool {
        let Some(info) = PARAMS.get(id) else {
            return false;
        };
        if !value.is_finite() {
            return false;
        }
        let normalized = value.clamp(0.0, 1.0);
        self.0[id] = if info.steps() > 0 {
            info.normalized(info.plain(normalized))
        } else {
            normalized
        };
        true
    }
}
