//! Portable assets. The UI reads the user's selection once. Projects, VST
//! chunks and saved scenes carry the data, never a path to reopen later.
use serde::{Deserialize, Serialize};
use std::{
    io::{Cursor, Read},
    path::Path,
    sync::{Arc, OnceLock},
};

pub const MAX_IR: usize = 2 * 1024 * 1024;
pub const MAX_NAM: usize = 4 * 1024 * 1024;
#[cfg(feature = "plugin")]
pub const MAX_STATE: usize = 12 * 1024 * 1024;
#[derive(Clone, Serialize, Deserialize)]
pub struct Attachment {
    pub name: String,
    #[serde(with = "packed")]
    data: Arc<[u8]>,
    // Immutable bytes are shared across clones and undo snapshots. Parse
    // once, never once per frame or per project validation.
    #[serde(skip)]
    cache: Arc<Cache>,
}
#[derive(Default)]
struct Cache {
    ir: OnceLock<Result<Wave, String>>,
    model: OnceLock<Result<(), String>>,
    has_cab: OnceLock<bool>,
}
impl std::fmt::Debug for Attachment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Attachment")
            .field("name", &self.name)
            .field("size", &self.data.len())
            .finish()
    }
}
impl PartialEq for Attachment {
    fn eq(&self, b: &Self) -> bool {
        self.name == b.name && (Arc::ptr_eq(&self.data, &b.data) || self.data == b.data)
    }
}
mod packed {
    use super::*;
    use base64::{Engine, engine::general_purpose::STANDARD};
    pub fn serialize<S: serde::Serializer>(bytes: &Arc<[u8]>, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&STANDARD.encode(bytes))
    }
    pub fn deserialize<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Arc<[u8]>, D::Error> {
        let b = String::deserialize(d)?;
        if b.len() > MAX_NAM * 4 / 3 + 4 {
            return Err(serde::de::Error::custom("Forge file too large"));
        }
        STANDARD
            .decode(b)
            .map(Arc::from)
            .map_err(serde::de::Error::custom)
    }
}
#[derive(Default, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Capture {
    #[default]
    None,
    Clean,
    Driven,
    File(Attachment),
}
impl Capture {
    pub fn name(&self) -> &str {
        match self {
            Self::None => "Forge amp",
            Self::Clean => "RiffSmith Clean",
            Self::Driven => "RiffSmith Distorted",
            Self::File(f) => &f.name,
        }
    }
    pub(crate) fn bytes(&self) -> Option<&[u8]> {
        match self {
            Self::None => None,
            Self::Clean => Some(include_bytes!("../library/riffsmith-clean.nam")),
            Self::Driven => Some(include_bytes!("../library/riffsmith-distorted.nam")),
            Self::File(f) => Some(&f.data),
        }
    }
    pub fn has_cab(&self) -> bool {
        match self {
            Self::Clean | Self::Driven => true,
            Self::File(file) => *file.cache.has_cab.get_or_init(|| {
                serde_json::from_slice::<Metadata>(&file.data)
                    .ok()
                    .is_some_and(|m| m.has_cab())
            }),
            _ => false,
        }
    }
}
#[derive(Deserialize)]
pub(crate) struct Metadata {
    metadata: Option<serde_json::Value>,
}
impl Metadata {
    fn has_cab(&self) -> bool {
        self.metadata
            .as_ref()
            .and_then(|m| m.get("gear_type")?.as_str())
            .is_some_and(|s| matches!(s, "amp_cab" | "amp+cab" | "full_rig" | "rig"))
    }
}
#[derive(Default, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Assets {
    #[serde(default, skip_serializing_if = "crate::MidiMap::is_default")]
    pub midi: crate::MidiMap,
    pub ir: [Option<Attachment>; 2],
    pub capture: Capture,
}
impl Assets {
    pub fn empty(&self) -> bool {
        self.midi.is_default()
            && self.ir.iter().all(Option::is_none)
            && self.capture == Capture::None
    }
    pub fn check(&self) -> Result<(), String> {
        if !self.midi.valid() {
            return Err("Invalid or duplicate MIDI assignment".into());
        }
        for ir in self.ir.iter().flatten() {
            if ir.name.len() > 512 || ir.data.len() > MAX_IR {
                return Err("Invalid IR size".into());
            }
            ir.ir()?;
        }
        if let Capture::File(n) = &self.capture {
            if n.name.len() > 512 || n.data.len() > MAX_NAM {
                return Err("Invalid amp file size".into());
            }
            n.validate_nam()?;
        }
        Ok(())
    }
}
pub(crate) fn read_limited(path: &Path, limit: usize) -> Result<Vec<u8>, String> {
    let mut data = vec![];
    let mut file = std::fs::File::open(path)
        .map_err(|_| "Unable to open that file")?
        .take(limit as u64 + 1);
    file.read_to_end(&mut data)
        .map_err(|_| "Cannot read file")?;
    if data.len() > limit {
        return Err(format!("File exceeds {} MB", limit >> 20));
    }
    Ok(data)
}
impl Attachment {
    pub fn load(path: &Path, nam: bool) -> Result<Self, String> {
        let data = read_limited(path, if nam { MAX_NAM } else { MAX_IR })?;
        let name = path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .chars()
            .take(112)
            .collect();
        let file = Self {
            name,
            data: data.into(),
            cache: Default::default(),
        };
        if nam {
            file.validate_nam()?;
        } else {
            file.ir()?;
        }
        Ok(file)
    }
    pub fn from_ir(bytes: Vec<u8>, name: &str) -> Result<Self, String> {
        let file = Self {
            name: name.chars().take(112).collect(),
            data: bytes.into(),
            cache: Default::default(),
        };
        file.ir()?;
        Ok(file)
    }
    fn validate_nam(&self) -> Result<(), String> {
        self.cache
            .model
            .get_or_init(|| crate::neural::build(&self.data).map(drop))
            .clone()
    }
    pub(crate) fn ir(&self) -> Result<&Wave, String> {
        self.cache
            .ir
            .get_or_init(|| self.decode_ir())
            .as_ref()
            .map_err(Clone::clone)
    }
    fn decode_ir(&self) -> Result<Wave, String> {
        if self.data.len() > MAX_IR {
            return Err("IR exceeds 2 MB".into());
        }
        let wave = wave(&self.data, 1.)?;
        if wave.sides[0].len() > wave.rate as usize / 4 {
            return Err("Use a cabinet IR of 250 ms or less".into());
        }
        if wave.sides.iter().flatten().all(|x| x.abs() < 1e-8) {
            return Err("Cabinet IR is silent".into());
        }
        Ok(wave)
    }
}
pub(crate) struct Wave {
    pub sides: [Vec<f32>; 2],
    pub rate: u32,
}
pub(crate) fn wave(data: &[u8], max_seconds: f32) -> Result<Wave, String> {
    use hound::{SampleFormat, WavReader};
    let mut w = WavReader::new(Cursor::new(data)).map_err(|_| "Choose a PCM or float WAV")?;
    let spec = w.spec();
    if !(1..=2).contains(&spec.channels) || !(8000..=384000).contains(&spec.sample_rate) {
        return Err("Choose a mono or stereo WAV at 8–384 kHz".into());
    }
    let limit = (spec.sample_rate as f32 * max_seconds) as usize * spec.channels as usize;
    let mut sides = [Vec::new(), Vec::new()];
    let mut sample = |i: usize, x: f32| -> Result<(), String> {
        if !x.is_finite() || x.abs() > 32. {
            return Err("Invalid WAV sample".into());
        }
        sides[i % spec.channels as usize].push(x);
        Ok(())
    };
    match spec.sample_format {
        SampleFormat::Float => {
            for (i, v) in w.samples::<f32>().take(limit).enumerate() {
                sample(i, v.map_err(|_| "Invalid float WAV")?)?
            }
        }
        SampleFormat::Int => {
            let scale = 2f32.powi(1 - spec.bits_per_sample as i32);
            for (i, v) in w.samples::<i32>().take(limit).enumerate() {
                sample(i, v.map_err(|_| "Invalid PCM WAV")? as f32 * scale)?
            }
        }
    }
    if spec.channels == 1 {
        sides[1] = sides[0].clone()
    }
    if sides[0].is_empty() || sides[0].len() != sides[1].len() {
        return Err("Incomplete WAV".into());
    }
    Ok(Wave {
        sides,
        rate: spec.sample_rate,
    })
}

// Windowed sinc for preparing file data at the session rate, outside process().
pub(crate) fn resample(x: &[f32], src: f32, dst: f32) -> Vec<f32> {
    if src == dst {
        return x.to_vec();
    }
    let ratio = src as f64 / dst as f64;
    let size = ((x.len() as f64 / ratio).round() as usize).max(1);
    let bandwidth = (1.0 / ratio).min(1.) * 0.965;
    let width = (16. / bandwidth).ceil() as i64;
    (0..size)
        .map(|i| {
            let at = i as f64 * ratio;
            let k = at.floor() as i64;
            let mut y = 0.;
            for j in (k - width + 1).max(0)..=(k + width).min(x.len() as i64 - 1) {
                let t = (j as f64 - at) * std::f64::consts::PI;
                let w = 0.5 + 0.5 * (t / width as f64).cos();
                y += x[j as usize] as f64
                    * w
                    * if t.abs() < 1e-9 {
                        bandwidth
                    } else {
                        (t * bandwidth).sin() / t
                    };
            }
            y as f32
        })
        .collect()
}

pub const TAKES: [&str; 6] = [
    "Strat  ·  026",
    "Strat  ·  050",
    "Strat  ·  059",
    "Palm mute",
    "Chords",
    "Harmonics",
];
pub(crate) fn di_pcm(id: usize) -> &'static [u8] {
    match id {
        0 => include_bytes!("../library/026.pcm"),
        1 => include_bytes!("../library/050.pcm"),
        2 => include_bytes!("../library/059.pcm"),
        3 => include_bytes!("../library/palm.pcm"),
        4 => include_bytes!("../library/strum.pcm"),
        5 => include_bytes!("../library/bells.pcm"),
        _ => &[],
    }
}
pub(crate) fn di_sample(id: usize, position: f32) -> Option<f32> {
    let pcm = di_pcm(id);
    let n = (position as usize) * 2;
    let pair = pcm.get(n..n + 4)?;
    let a = i16::from_le_bytes([pair[0], pair[1]]) as f32;
    let b = i16::from_le_bytes([pair[2], pair[3]]) as f32;
    Some((a + (b - a) * position.fract()) / 32768.)
}
pub fn dry_take(id: usize, rate: u32) -> Vec<[f32; 2]> {
    if !(8000..=384000).contains(&rate) || id >= TAKES.len() {
        return Vec::new();
    }
    let limit = di_pcm(id).len() as u64 * rate as u64 / 96000 + 1;
    (0..limit)
        .map_while(|i| di_sample(id, i as f32 * 48000. / rate as f32).map(|v| [v; 2]))
        .collect()
}
