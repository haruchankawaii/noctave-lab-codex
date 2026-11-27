use std::{
    fs, io,
    path::Path,
    sync::{Arc, Mutex, Weak},
};

pub const RATE: f32 = 48_000.0;
pub const LOOP_FADE: usize = 1536;
const STYLES: usize = 7;
const RECORD: usize = 28;
const MAX_BYTES: u64 = 175 * 1024 * 1024;

#[derive(Clone, Copy, Debug)]
pub struct Sample {
    pub frames: usize,
    pub root: u8,
    pub tune: f64,
    pub loop_start: usize,
    pub loop_end: usize,
    pub loop_gain: f32,
    offset: usize,
}

#[derive(Default)]
struct Layer {
    velocity: u8,
    takes: Vec<Sample>,
}

pub struct Bank {
    pcm: Box<[u8]>,
    zones: [[Vec<Layer>; 128]; STYLES],
    nearest: [[u8; 128]; STYLES],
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
            .map_err(|_| io::Error::other("Bass bank unavailable"))?;
        if let Some(bank) = shared.upgrade() {
            return Ok(bank);
        }
        let bank = Arc::new(Self::open(path)?);
        *shared = Arc::downgrade(&bank);
        Ok(bank)
    }

    fn open(path: &Path) -> io::Result<Self> {
        let invalid = || io::Error::new(io::ErrorKind::InvalidData, "Invalid Electric Bass.pcm");
        if !(16..=MAX_BYTES).contains(&fs::metadata(path)?.len()) {
            return Err(invalid());
        }
        let pcm = fs::read(path)?.into_boxed_slice();
        if pcm.get(..8) != Some(b"NCTBAS01") || pcm.get(8..12) != Some(&(RATE as u32).to_le_bytes())
        {
            return Err(invalid());
        }
        let count =
            u32::from_le_bytes(pcm.get(12..16).ok_or_else(invalid)?.try_into().unwrap()) as usize;
        if !(64..=2048).contains(&count) {
            return Err(invalid());
        }
        let base = 16 + count * RECORD;
        let mut zones =
            std::array::from_fn::<_, STYLES, _>(|_| std::array::from_fn(|_| Vec::<Layer>::new()));
        let mut previous = None;
        let mut next = base;
        for record in pcm
            .get(16..base)
            .ok_or_else(invalid)?
            .as_chunks::<RECORD>()
            .0
        {
            let word = |index| u32::from_le_bytes(record[index..index + 4].try_into().unwrap());
            let [style, root, velocity, take] = record[..4].try_into().unwrap();
            let order = [style, root, velocity, take];
            let offset = word(4) as usize * 2 + base;
            let frames = word(8) as usize;
            let tune = f64::from(f32::from_bits(word(12)));
            let (loop_start, loop_end) = (word(16) as usize, word(20) as usize);
            let loop_gain = f32::from_bits(word(24));
            if previous.is_some_and(|last| order <= last)
                || offset != next
                || !(4..=192_000).contains(&frames)
                || !(0.92..=1.08).contains(&tune)
                || !(0.08..=1.0).contains(&loop_gain)
                || !(1..=127).contains(&velocity)
                || ((loop_start, loop_end) != (0, 0)
                    && (loop_start < LOOP_FADE
                        || loop_end <= loop_start + LOOP_FADE
                        || loop_end >= frames - 2))
            {
                return Err(invalid());
            }
            previous = Some(order);
            next = offset
                .checked_add(frames * 2)
                .filter(|end| *end <= pcm.len())
                .ok_or_else(invalid)?;
            let layers = zones
                .get_mut(style as usize)
                .and_then(|roots| roots.get_mut(root as usize))
                .ok_or_else(invalid)?;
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
                loop_gain,
                offset,
            });
        }
        if next != pcm.len() {
            return Err(invalid());
        }
        let mut nearest = [[0; 128]; STYLES];
        for (style, roots) in zones.iter().enumerate() {
            let recorded: Vec<_> = roots
                .iter()
                .enumerate()
                .filter_map(|(key, zones)| (!zones.is_empty()).then_some(key))
                .collect();
            if recorded.is_empty() {
                return Err(invalid());
            }
            for (pitch, nearest) in nearest[style].iter_mut().enumerate() {
                *nearest = *recorded
                    .iter()
                    .min_by_key(|&&root| pitch.abs_diff(root))
                    .unwrap() as u8;
            }
        }
        Ok(Self {
            pcm,
            zones,
            nearest,
        })
    }

    pub fn select(&self, style: usize, key: u8, velocity: u8, take: usize) -> Sample {
        let root = self.nearest[style][usize::from(key)];
        let layers = &self.zones[style][usize::from(root)];
        let layer = layers
            .iter()
            .min_by_key(|layer| velocity.abs_diff(layer.velocity))
            .unwrap();
        layer.takes[take % layer.takes.len()]
    }

    #[inline]
    pub fn read(&self, sample: Sample, phase: f64) -> Option<f32> {
        let index = phase as usize;
        if index >= sample.frames - 1 {
            return None;
        }
        let pcm = |index: usize| {
            let at = sample.offset + index * 2;
            f32::from(i16::from_le_bytes([self.pcm[at], self.pcm[at + 1]])) * (1.0 / 32768.0)
        };
        let a = pcm(index);
        let b = pcm(index + 1);
        let t = (phase - index as f64) as f32;
        if index > 0 && index + 2 < sample.frames {
            let slope_a = (b - pcm(index - 1)) * 0.5;
            let slope_b = (pcm(index + 2) - a) * 0.5;
            let d = b - a;
            Some(
                a + t
                    * (slope_a
                        + t * (3.0 * d - 2.0 * slope_a - slope_b
                            + t * (slope_a + slope_b - 2.0 * d))),
            )
        } else {
            Some(a + t * (b - a))
        }
    }
}
