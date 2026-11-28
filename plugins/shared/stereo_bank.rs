use std::{
    fs, io,
    path::Path,
    sync::{Arc, Mutex, Weak},
};

use crate::profile::{BANK_MAGIC, BANK_RESOURCE, BANK_SOURCES};

pub const RATE: f64 = 44_100.0;
pub const CROSSFADE: usize = 2048;
const RECORD: usize = 24;
const MAX_BYTES: u64 = 320 * 1024 * 1024;
const MAX_FRAMES: usize = RATE as usize * 16;
const FIXED: u8 = 2;
const NATURAL_SCALE: u8 = 4;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    pub frames: usize,
    pub root: u8,
    pub tune: f64,
    pub loop_start: usize,
    pub loop_end: usize,
    pub fixed: bool,
    channels: usize,
    offset: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mapping {
    Natural,
    Chromatic,
    Extended,
}

struct Layer {
    velocity: u8,
    takes: Vec<Sample>,
}

struct Source {
    flags: u8,
    notes: [Vec<Layer>; 128],
    nearest: [u8; 128],
}

pub struct Bank {
    pcm: Box<[u8]>,
    sources: Vec<Source>,
}

static SHARED: Mutex<Weak<Bank>> = Mutex::new(Weak::new());

#[cfg(windows)]
pub fn clear_shared() {
    if let Ok(mut shared) = SHARED.lock() {
        *shared = Weak::new();
    }
}

impl Bank {
    pub fn shared(path: &Path) -> io::Result<Arc<Self>> {
        let mut shared = SHARED
            .lock()
            .map_err(|_| io::Error::other(format!("{BANK_RESOURCE} is unavailable")))?;
        if let Some(bank) = shared.upgrade() {
            return Ok(bank);
        }
        let bank = Arc::new(Self::open(path)?);
        *shared = Arc::downgrade(&bank);
        Ok(bank)
    }

    fn open(path: &Path) -> io::Result<Self> {
        let invalid = || {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("Invalid {BANK_RESOURCE}"),
            )
        };
        if !(16..=MAX_BYTES).contains(&fs::metadata(path)?.len()) {
            return Err(invalid());
        }
        let pcm = fs::read(path)?.into_boxed_slice();
        if pcm.get(..8) != Some(BANK_MAGIC) || pcm.get(8..12) != Some(&(RATE as u32).to_le_bytes())
        {
            return Err(invalid());
        }
        let count =
            u32::from_le_bytes(pcm.get(12..16).ok_or_else(invalid)?.try_into().unwrap()) as usize;
        if !(BANK_SOURCES - 1..=4096).contains(&count) {
            return Err(invalid());
        }
        let base = 16 + count * RECORD;
        let mut sources: Vec<_> = (0..BANK_SOURCES)
            .map(|_| Source {
                flags: 0,
                notes: std::array::from_fn(|_| Vec::new()),
                nearest: [0; 128],
            })
            .collect();
        let mut expected = base;
        let mut previous = None;
        for record in pcm
            .get(16..base)
            .ok_or_else(invalid)?
            .as_chunks::<RECORD>()
            .0
        {
            let word = |index| u32::from_le_bytes(record[index..index + 4].try_into().unwrap());
            let [sound, root, velocity, flags] = record[..4].try_into().unwrap();
            let order = [sound, root, velocity];
            let offset = base + word(4) as usize;
            let frames = word(8) as usize;
            let tune = f64::from(f32::from_bits(word(12)));
            let (loop_start, loop_end) = (word(16) as usize, word(20) as usize);
            let channels = usize::from(flags & 1) + 1;
            if previous.is_some_and(|last| order < last)
                || offset != expected
                || flags & !7 != 0
                || sound == 0
                || !(1..=127).contains(&velocity)
                || !(4..=MAX_FRAMES).contains(&frames)
                || !(0.90..=1.11).contains(&tune)
                || ((loop_start, loop_end) != (0, 0)
                    && (loop_start <= CROSSFADE
                        || loop_end <= loop_start + CROSSFADE
                        || loop_end >= frames - 2))
            {
                return Err(invalid());
            }
            expected = offset
                .checked_add(frames * channels * 2)
                .filter(|end| *end <= pcm.len())
                .ok_or_else(invalid)?;
            let source = sources.get_mut(sound as usize).ok_or_else(invalid)?;
            let policy = flags & (FIXED | NATURAL_SCALE);
            if previous.is_some_and(|last| last[0] == sound && source.flags != policy) {
                return Err(invalid());
            }
            source.flags = policy;
            previous = Some(order);
            let layers = source.notes.get_mut(root as usize).ok_or_else(invalid)?;
            if layers.last().is_none_or(|last| last.velocity != velocity) {
                layers.push(Layer {
                    velocity,
                    takes: Vec::new(),
                });
            }
            layers.last_mut().unwrap().takes.push(Sample {
                frames,
                root,
                tune,
                loop_start,
                loop_end,
                fixed: policy & FIXED != 0,
                channels,
                offset,
            });
        }
        if expected != pcm.len() {
            return Err(invalid());
        }
        for source in sources.iter_mut().skip(1) {
            let recorded: Vec<_> = source
                .notes
                .iter()
                .enumerate()
                .filter_map(|(root, layers)| (!layers.is_empty()).then_some(root as u8))
                .collect();
            if recorded.is_empty() {
                return Err(invalid());
            }
            for (key, root) in source.nearest.iter_mut().enumerate() {
                *root = *recorded
                    .iter()
                    .min_by_key(|&&note| (key as u8).abs_diff(note))
                    .unwrap();
            }
        }
        Ok(Self { pcm, sources })
    }

    pub fn select(
        &self,
        sound: usize,
        key: u8,
        velocity: u8,
        take: usize,
        mode: Mapping,
    ) -> Option<Sample> {
        let source = self.sources.get(sound)?;
        let key = if source.flags & FIXED != 0 && mode == Mapping::Chromatic {
            60
        } else {
            key
        };
        let root = source.nearest[usize::from(key)];
        if source.flags & NATURAL_SCALE != 0 && mode == Mapping::Natural && key != root {
            return None;
        }
        let layers = &source.notes[usize::from(root)];
        let layer = layers
            .iter()
            .min_by_key(|layer| velocity.abs_diff(layer.velocity))?;
        Some(layer.takes[take % layer.takes.len()])
    }

    #[inline]
    pub fn play(&self, sample: Sample, position: &mut f64, delta: f64) -> Option<[f32; 2]> {
        let mut output = self.read(sample, *position)?;
        if delta < 0.0 {
            let fade = (*position as f32 / 227.0).min(1.0);
            output = output.map(|sample| sample * fade);
        } else if sample.loop_end > 0 {
            let end = sample.loop_end as f64;
            let start = sample.loop_start as f64;
            let remaining = end - *position;
            if remaining < CROSSFADE as f64 {
                let amount = 1.0 - (remaining / CROSSFADE as f64) as f32;
                let smooth = amount * amount * (3.0 - 2.0 * amount);
                let blend = self.read(sample, start - remaining)?;
                output = std::array::from_fn(|channel| {
                    output[channel] + smooth * (blend[channel] - output[channel])
                });
            }
            if *position + delta >= end {
                *position -= end - start;
            }
        }
        *position += delta;
        Some(output)
    }

    #[inline]
    fn read(&self, sample: Sample, position: f64) -> Option<[f32; 2]> {
        if position < 0.0 {
            return None;
        }
        let frame = position as usize;
        if frame >= sample.frames - 1 {
            return None;
        }
        let fract = (position - frame as f64) as f32;
        let read = |index, channel| {
            let offset = sample.offset + (index * sample.channels + channel) * 2;
            i16::from_le_bytes([self.pcm[offset], self.pcm[offset + 1]]) as f32 / 32768.0
        };
        let interpolated = |channel| {
            let a = read(frame, channel);
            let b = read(frame + 1, channel);
            let delta = b - a;
            if frame == 0 || frame + 2 >= sample.frames {
                return a + fract * delta;
            }
            let slope_a = (b - read(frame - 1, channel)) * 0.5;
            let slope_b = (read(frame + 2, channel) - a) * 0.5;
            a + fract
                * (slope_a
                    + fract
                        * (3.0 * delta - 2.0 * slope_a - slope_b
                            + fract * (slope_a + slope_b - 2.0 * delta)))
        };
        let left = interpolated(0);
        let right = if sample.channels == 2 {
            interpolated(1)
        } else {
            left
        };
        Some([left, right])
    }
}
