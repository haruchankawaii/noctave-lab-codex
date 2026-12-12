use crate::parameter::Parameter;

pub const SOUNDS: &[&str] = &[
    "Off",
    "Celesta",
    "Kalimba",
    "Mbira",
    "Vibraphone",
    "Bowed Vibes",
    "Marimba",
    "Glockenspiel",
    "Tube Bells",
    "Hand Chimes",
    "Wine Glass",
    "Water Glass",
    "Concert Harp",
    "Folk Harp",
    "Dan Tranh",
    "Bow Psaltery",
    "Pluck Psaltery",
    "FM Piano",
    "Clavisynth",
    "Lute Keys",
    "Solo Violin",
    "Violin Trem",
    "Solo Cello",
    "Cello Pizz",
    "Violins",
    "Strings Trem",
    "Violas",
    "Viola Trem",
    "Cellos",
    "Cello Trem",
    "Bass Bow",
    "Bass Trem",
    "Flute",
    "Clarinet",
    "Oboe",
    "Bassoon",
    "Horn",
    "Veiled Horn",
    "Alto Recorder",
    "Bass Recorder",
    "Ocarina",
    "Harmonica",
    "Air Flute",
    "Chapel Pipes",
    "Piano Mist",
    "Water Pad",
    "River Pad",
    "Fir Pad",
    "Moss Pad",
    "Blur Piano m",
    "Vocal Pad m",
    "Guitar Fog m",
    "Reverse I m",
    "Guitar Air m",
    "Reverse II m",
    "Voice LFO m",
    "Halo Pad m",
    "Vocal Air m",
    "Pine Grove",
    "Dry Leaves",
    "Skylight",
    "Solaris m",
    "Candle",
    "Oregon Surf",
    "Flyover",
    "Soft Rain",
    "Stream",
    "Rapids",
    "Breeze",
    "Day Forest",
    "Room Air",
];
pub const BEND_CENTER: f32 = 8192.0 / 16383.0;
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub enum Playback {
    Natural,
    Drift,
    Reverse,
    Freeze,
}

impl Playback {
    pub fn from_plain(value: f32) -> Self {
        match value as usize {
            1 => Self::Drift,
            2 => Self::Reverse,
            3 => Self::Freeze,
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
    C: Parameter::discrete("Layer C", SOUNDS);
    D: Parameter::discrete("Layer D", SOUNDS);
    ALevel: Parameter::continuous("A Level","%",0.,100.);
    BLevel: Parameter::continuous("B Level","%",0.,100.);
    CLevel: Parameter::continuous("C Level","%",0.,100.);
    DLevel: Parameter::continuous("D Level","%",0.,100.);
    APitch: Parameter::continuous("A Pitch","st",-24.,24.);
    BPitch: Parameter::continuous("B Pitch","st",-24.,24.);
    CPitch: Parameter::continuous("C Pitch","st",-24.,24.);
    DPitch: Parameter::continuous("D Pitch","st",-24.,24.);
    X: Parameter::continuous("Blend X","%",0.,100.);
    Y: Parameter::continuous("Blend Y","%",0.,100.);
    Mode: Parameter::discrete("B Grains", &["Natural","Drift","Reverse","Freeze"]);
    Grain: Parameter::continuous("Grain Size","ms",40.,600.);
    Motion: Parameter::continuous("Movement","%",0.,100.);
    Speed: Parameter::continuous("Cycle","s",1.,32.);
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

include!("scenes.rs");
