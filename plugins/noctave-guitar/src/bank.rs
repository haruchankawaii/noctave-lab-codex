use std::{
    fs, io,
    path::Path,
    sync::{Arc, Mutex, Weak},
};

pub const OPEN: [i16; 6] = [40, 45, 50, 55, 59, 64];
pub const RATE: f32 = 48_000.0;
pub const FRETS: usize = 23;
const PICKUPS: usize = 2;
const MODES: usize = 7;
const BASE_ENTRIES: usize = PICKUPS * (2 * 6 * FRETS + 3 * 6) - 4;
const MAX_ENTRIES: usize = BASE_ENTRIES + PICKUPS * 2 * 6 * FRETS;
const RECORD_SIZE: usize = 24;
const HEADER_SIZE: usize = 16;
const LIMIT: u64 = 165 * 1024 * 1024;
pub const LOOP_FADE: usize = 1024;

#[derive(Clone, Copy, Default)]
pub struct Sample {
    pub frames: usize,
    pub fret: usize,
    pub tune: f64,
    pub loop_start: usize,
    pub loop_end: usize,
    pub loop_gain: f32,
    offset: usize,
}

pub struct Bank {
    pcm: Box<[u8]>,
    samples: [[[[Sample; FRETS]; 6]; MODES]; PICKUPS],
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
            .map_err(|_| io::Error::other("Guitar bank loader interrupted"))?;
        if let Some(bank) = shared.upgrade() {
            return Ok(bank);
        }
        let bank = Arc::new(Self::open(path)?);
        *shared = Arc::downgrade(&bank);
        Ok(bank)
    }

    fn open(path: &Path) -> io::Result<Self> {
        let invalid = || io::Error::new(io::ErrorKind::InvalidData, "Invalid Electric Guitar.pcm");
        let minimum = HEADER_SIZE + BASE_ENTRIES * RECORD_SIZE;
        if !(minimum as u64..=LIMIT).contains(&fs::metadata(path)?.len()) {
            return Err(invalid());
        }
        let pcm = fs::read(path)?.into_boxed_slice();
        if pcm.get(..8) != Some(b"NCTGTR02") || pcm.get(8..12) != Some(&(RATE as u32).to_le_bytes())
        {
            return Err(invalid());
        }
        let count = u32::from_le_bytes(pcm[12..16].try_into().unwrap()) as usize;
        if !(BASE_ENTRIES..=MAX_ENTRIES).contains(&count) {
            return Err(invalid());
        }
        let base = HEADER_SIZE + count * RECORD_SIZE;
        let mut samples = [[[[Sample::default(); FRETS]; 6]; MODES]; PICKUPS];
        let mut next = base;
        for record in pcm
            .get(HEADER_SIZE..base)
            .ok_or_else(invalid)?
            .as_chunks::<RECORD_SIZE>()
            .0
        {
            let [pickup, mode, string, fret] = record[..4].try_into().unwrap_or([255; 4]);
            let offset = u32::from_le_bytes(record[4..8].try_into().unwrap()) as usize * 2 + base;
            let frames = u32::from_le_bytes(record[8..12].try_into().unwrap()) as usize;
            let tune = f64::from(f32::from_le_bytes(record[12..16].try_into().unwrap()));
            let loop_start = u32::from_le_bytes(record[16..20].try_into().unwrap()) as usize;
            let loop_end = u32::from_le_bytes(record[20..24].try_into().unwrap()) as usize;
            let slot = samples
                .get_mut(pickup as usize)
                .and_then(|modes| modes.get_mut(mode as usize))
                .and_then(|strings| strings.get_mut(string as usize))
                .and_then(|frets| frets.get_mut(fret as usize))
                .filter(|slot| slot.frames == 0)
                .ok_or_else(invalid)?;
            if offset != next
                || frames < 4
                || !(0.95..=1.05).contains(&tune)
                || ((2..=4).contains(&mode) && fret != 0)
                || ((loop_start, loop_end) != (0, 0)
                    && ((1..=4).contains(&mode)
                        || loop_start < LOOP_FADE
                        || loop_start + LOOP_FADE >= loop_end
                        || loop_end >= frames - 1))
            {
                return Err(invalid());
            }
            next = offset
                .checked_add(frames * 2)
                .filter(|end| *end <= pcm.len())
                .ok_or_else(invalid)?;
            let energy = |end: usize| {
                let last = offset + end * 2;
                pcm[last - 2 * LOOP_FADE..last]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|&word| f32::from(i16::from_le_bytes(word)).powi(2))
                    .sum::<f32>()
            };
            *slot = Sample {
                frames,
                fret: usize::from(fret),
                tune,
                loop_start,
                loop_end,
                loop_gain: if loop_end == 0 {
                    1.0
                } else {
                    (energy(loop_end) / energy(loop_start).max(1.0))
                        .sqrt()
                        .clamp(0.05, 0.985)
                },
                offset,
            };
        }
        if next != pcm.len() {
            return Err(invalid());
        }
        for (pickup, modes) in samples.iter().enumerate() {
            for (mode, strings) in modes.iter().take(5).enumerate() {
                for (string, frets) in strings.iter().enumerate() {
                    let start = usize::from(pickup == 1 && mode == 1 && (1..=4).contains(&string));
                    let end = if mode < 2 { FRETS } else { 1 };
                    if frets[start..end].iter().any(|sample| sample.frames == 0) {
                        return Err(invalid());
                    }
                }
            }
        }
        Ok(Self { pcm, samples })
    }

    pub fn legato(
        &self,
        pickup: usize,
        ascending: bool,
        string: usize,
        fret: usize,
    ) -> Option<Sample> {
        let mode = if ascending { 5 } else { 6 };
        self.samples[pickup][mode][string][fret.saturating_sub(2)..=(fret + 2).min(FRETS - 1)]
            .iter()
            .filter(|sample| sample.frames > 0)
            .min_by_key(|sample| sample.fret.abs_diff(fret))
            .copied()
    }

    pub fn sample(&self, pickup: usize, mode: usize, string: usize, fret: usize) -> Sample {
        let frets = &self.samples[pickup][mode][string];
        if frets[fret].frames > 0 {
            frets[fret]
        } else {
            frets[1]
        }
    }

    #[inline]
    pub fn read(&self, sample: Sample, phase: f64) -> Option<f32> {
        let index = phase as usize;
        if index >= sample.frames - 1 {
            return None;
        }
        let at = sample.offset + index * 2;
        let a = f32::from(i16::from_le_bytes([self.pcm[at], self.pcm[at + 1]]));
        let b = f32::from(i16::from_le_bytes([self.pcm[at + 2], self.pcm[at + 3]]));
        Some((a + (b - a) * (phase - index as f64) as f32) * (1.0 / 32768.0))
    }
}
