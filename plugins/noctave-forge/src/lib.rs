mod bank;
pub use bank::*;
mod dsp;
pub use dsp::*;
mod editor;
pub use editor::*;
#[cfg(all(feature = "plugin", windows))]
mod view;
#[cfg(feature = "plugin")]
mod vst;
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Patch(pub [f32; N]);
impl Patch {
    pub fn defaults() -> Self {
        factory()[0].patch
    }
    pub fn check(&self) -> bool {
        self.0.iter().all(|v| (0.0..=1.0).contains(v))
    }
    pub fn v(&self, i: usize) -> f32 {
        PARAMS[i].plain(self.0[i])
    }
    pub fn ix(&self, i: usize) -> usize {
        self.v(i) as usize
    }
    pub fn put(&mut self, i: usize, x: f32) {
        self.0[i] = PARAMS[i].normalized(x)
    }
    pub fn set_normalized(&mut self, i: usize, x: f32) -> bool {
        if i >= N || !(0.0..=1.0).contains(&x) {
            return false;
        }
        self.0[i] = x;
        true
    }
}
impl serde::Serialize for Patch {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.0.as_slice().serialize(s)
    }
}
impl<'de> serde::Deserialize<'de> for Patch {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let v = Vec::<f32>::deserialize(d)?;
        let a = Self(
            v.try_into()
                .map_err(|_| serde::de::Error::custom("Forge parameter count"))?,
        );
        if !a.check() {
            return Err(serde::de::Error::custom("Forge value"));
        }
        Ok(a)
    }
}
pub const N: usize = 99;
pub struct Param {
    pub id: usize,
    pub name: &'static str,
    pub unit: &'static str,
    min: f32,
    max: f32,
    discrete: bool,
}
impl Param {
    pub fn steps(&self) -> i32 {
        if self.discrete { self.max as i32 } else { 0 }
    }
    pub fn plain(&self, x: f32) -> f32 {
        let y = self.min + x.clamp(0., 1.) * (self.max - self.min);
        if self.discrete { y.round() } else { y }
    }
    pub fn normalized(&self, x: f32) -> f32 {
        ((x - self.min) / (self.max - self.min)).clamp(0., 1.)
    }
    pub fn display(&self, x: f32) -> String {
        let v = self.plain(x);
        if let Some(s) = options(self.id).get(v as usize) {
            return s.to_string();
        }
        if self.id == 0 {
            return factory()[v as usize].name.into();
        }
        if self.discrete {
            return format!("{v:.0}");
        }
        format!("{v:.1}{}", self.unit)
    }
    pub fn parse(&self, text: &str) -> Option<f32> {
        if let Some(i) = options(self.id)
            .iter()
            .position(|s| s.eq_ignore_ascii_case(text))
        {
            return Some(self.normalized(i as f32));
        }
        let v = text
            .trim()
            .trim_end_matches(self.unit)
            .trim()
            .replace(',', ".")
            .parse::<f32>()
            .ok()?;
        v.is_finite().then(|| self.normalized(v))
    }
}
pub static PARAMS: [Param; N] = [
    Param {
        id: 0,
        name: "Preset",
        unit: "",
        min: 0f32,
        max: 479f32,
        discrete: true,
    },
    Param {
        id: 1,
        name: "Scene",
        unit: "",
        min: 0f32,
        max: 3f32,
        discrete: true,
    },
    Param {
        id: 2,
        name: "Gain",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 3,
        name: "Body",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 4,
        name: "Clarity",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 5,
        name: "Air",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 6,
        name: "Tight",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 7,
        name: "Width",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 8,
        name: "Space",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 9,
        name: "Output",
        unit: " dB",
        min: -30f32,
        max: 9f32,
        discrete: false,
    },
    Param {
        id: 10,
        name: "Input",
        unit: " dB",
        min: -24f32,
        max: 18f32,
        discrete: false,
    },
    Param {
        id: 11,
        name: "Gate",
        unit: " dB",
        min: -90f32,
        max: -20f32,
        discrete: false,
    },
    Param {
        id: 12,
        name: "Release",
        unit: " ms",
        min: 15f32,
        max: 500f32,
        discrete: false,
    },
    Param {
        id: 13,
        name: "Quality",
        unit: "",
        min: 0f32,
        max: 2f32,
        discrete: true,
    },
    Param {
        id: 14,
        name: "Bypass",
        unit: "",
        min: 0f32,
        max: 1f32,
        discrete: true,
    },
    Param {
        id: 15,
        name: "Amp A",
        unit: "",
        min: 0f32,
        max: 23f32,
        discrete: true,
    },
    Param {
        id: 16,
        name: "Amp B",
        unit: "",
        min: 0f32,
        max: 23f32,
        discrete: true,
    },
    Param {
        id: 17,
        name: "Blend",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 18,
        name: "Pan A",
        unit: "%",
        min: -100f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 19,
        name: "Pan B",
        unit: "%",
        min: -100f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 20,
        name: "Cab A",
        unit: "",
        min: 0f32,
        max: 31f32,
        discrete: true,
    },
    Param {
        id: 21,
        name: "Cab B",
        unit: "",
        min: 0f32,
        max: 31f32,
        discrete: true,
    },
    Param {
        id: 22,
        name: "Mic A",
        unit: "",
        min: 0f32,
        max: 11f32,
        discrete: true,
    },
    Param {
        id: 23,
        name: "Mic B",
        unit: "",
        min: 0f32,
        max: 11f32,
        discrete: true,
    },
    Param {
        id: 24,
        name: "Position A",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 25,
        name: "Position B",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 26,
        name: "Distance A",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 27,
        name: "Distance B",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 28,
        name: "Bass",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 29,
        name: "Middle",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 30,
        name: "Treble",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 31,
        name: "Presence",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 32,
        name: "Master",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 33,
        name: "Depth",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 34,
        name: "Sag",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 35,
        name: "Bias",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 36,
        name: "Feedback",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 37,
        name: "Transformer",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 38,
        name: "Tube",
        unit: "",
        min: 0f32,
        max: 4f32,
        discrete: true,
    },
    Param {
        id: 39,
        name: "Bright",
        unit: "",
        min: 0f32,
        max: 1f32,
        discrete: true,
    },
    Param {
        id: 40,
        name: "Impedance",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 41,
        name: "Clean mix",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 42,
        name: "Pickup",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 43,
        name: "Definition",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 44,
        name: "Attack",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 45,
        name: "Punch",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 46,
        name: "Chug",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 47,
        name: "Low tame",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 48,
        name: "Thickness",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 49,
        name: "Harmonics",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 50,
        name: "Fizz cut",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 51,
        name: "Mud cut",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 52,
        name: "De-ring",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 53,
        name: "Dynamic air",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 54,
        name: "Sustain",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 55,
        name: "Fret noise",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 56,
        name: "Doubler",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 57,
        name: "Pedal 1",
        unit: "",
        min: 0f32,
        max: 48f32,
        discrete: true,
    },
    Param {
        id: 58,
        name: "Pedal 2",
        unit: "",
        min: 0f32,
        max: 48f32,
        discrete: true,
    },
    Param {
        id: 59,
        name: "Pedal 3",
        unit: "",
        min: 0f32,
        max: 48f32,
        discrete: true,
    },
    Param {
        id: 60,
        name: "Pedal 4",
        unit: "",
        min: 0f32,
        max: 48f32,
        discrete: true,
    },
    Param {
        id: 61,
        name: "Amount 1",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 62,
        name: "Amount 2",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 63,
        name: "Amount 3",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 64,
        name: "Amount 4",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 65,
        name: "Pre slots",
        unit: "",
        min: 0f32,
        max: 4f32,
        discrete: true,
    },
    Param {
        id: 66,
        name: "Modulation",
        unit: "",
        min: 0f32,
        max: 6f32,
        discrete: true,
    },
    Param {
        id: 67,
        name: "Rate",
        unit: " Hz",
        min: 0.05f32,
        max: 8f32,
        discrete: false,
    },
    Param {
        id: 68,
        name: "Depth FX",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 69,
        name: "Delay",
        unit: "",
        min: 0f32,
        max: 8f32,
        discrete: true,
    },
    Param {
        id: 70,
        name: "Time",
        unit: " ms",
        min: 30f32,
        max: 980f32,
        discrete: false,
    },
    Param {
        id: 71,
        name: "Repeats",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 72,
        name: "Delay mix",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 73,
        name: "Reverb",
        unit: "",
        min: 0f32,
        max: 10f32,
        discrete: true,
    },
    Param {
        id: 74,
        name: "Decay",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 75,
        name: "Damping",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 76,
        name: "Verb mix",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 77,
        name: "Creative",
        unit: "",
        min: 0f32,
        max: 12f32,
        discrete: true,
    },
    Param {
        id: 78,
        name: "Texture",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 79,
        name: "Studio",
        unit: "",
        min: 0f32,
        max: 6f32,
        discrete: true,
    },
    Param {
        id: 80,
        name: "Finish",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 81,
        name: "High pass",
        unit: " Hz",
        min: 25f32,
        max: 200f32,
        discrete: false,
    },
    Param {
        id: 82,
        name: "Low pass",
        unit: " Hz",
        min: 2500f32,
        max: 16000f32,
        discrete: false,
    },
    Param {
        id: 83,
        name: "Phase B",
        unit: "",
        min: 0f32,
        max: 1f32,
        discrete: true,
    },
    Param {
        id: 84,
        name: "Room",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 85,
        name: "Gain B",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 86,
        name: "Mic blend",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 87,
        name: "Angle",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 88,
        name: "Mic offset",
        unit: " ms",
        min: 0f32,
        max: 10f32,
        discrete: false,
    },
    Param {
        id: 89,
        name: "Sync",
        unit: "",
        min: 0f32,
        max: 4f32,
        discrete: true,
    },
    Param {
        id: 90,
        name: "Tempo",
        unit: " bpm",
        min: 40f32,
        max: 240f32,
        discrete: false,
    },
    Param {
        id: 91,
        name: "Wet",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 92,
        name: "Polarity",
        unit: "",
        min: 0f32,
        max: 1f32,
        discrete: true,
    },
    Param {
        id: 93,
        name: "Pedal tone",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 94,
        name: "Pedal drive",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 95,
        name: "Pedal speed",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 96,
        name: "Pre verb",
        unit: "",
        min: 0f32,
        max: 1f32,
        discrete: true,
    },
    Param {
        id: 97,
        name: "De-noise",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
    Param {
        id: 98,
        name: "Morph",
        unit: "%",
        min: 0f32,
        max: 100f32,
        discrete: false,
    },
];

#[cfg(test)]
mod tests;
