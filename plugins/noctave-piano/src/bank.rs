use memmap2::{Mmap, MmapOptions};
use std::{
    fs::File,
    io,
    path::Path,
    sync::{Arc, Mutex, Weak},
};

pub const MIN_KEY: u8 = 21;
pub const MAX_KEY: u8 = 108;
pub const RATE: f32 = 48_000.0;
const RECORD_SIZE: usize = 16;
const HEADER_SIZE: usize = 16;
const ENTRIES: usize = 641;
const ROOTS: usize = 30;
const STRINGS: usize = 23;
const KEYS: usize = 88;
const LAYERS: usize = 16;
const FRAME_BYTES: usize = 6;
// The original SFZ velocity boundaries correspond to actual recorded attacks.
const VELOCITY_TOP: [u8; LAYERS] = [
    26, 34, 36, 43, 46, 50, 56, 64, 72, 80, 88, 96, 104, 112, 120, 127,
];

#[derive(Clone, Copy, Default)]
pub struct Sample {
    pub root: u8,
    pub frames: usize,
    offset: usize,
}

pub struct Bank {
    data: Mmap,
    _file: File,
    attacks: [[Sample; LAYERS]; ROOTS],
    hammer: [Sample; KEYS],
    resonance: [[Sample; 3]; STRINGS],
    pedal: [[Sample; 2]; 2],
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
            .map_err(|_| io::Error::other("Piano bank loader interrupted"))?;
        if let Some(bank) = shared.upgrade() {
            return Ok(bank);
        }
        let bank = Arc::new(Self::open(path)?);
        *shared = Arc::downgrade(&bank);
        Ok(bank)
    }

    pub fn open(path: &Path) -> io::Result<Self> {
        let mut options = File::options();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(1); // Share readers. A mapped sample bank stays immutable.
        }
        let file = options.open(path)?;
        // The bank is a packaged, read-only resource. The Windows handle denies
        // writes and deletion while any voice can address these pages.
        let data = unsafe { MmapOptions::new().map(&file)? };
        let invalid = || {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "Invalid or incomplete Concert Grand.pcm",
            )
        };
        if data.get(..8) != Some(b"NCTPNO01")
            || data.get(8..12) != Some(&48_000_u32.to_le_bytes())
            || data.get(12..16) != Some(&(ENTRIES as u32).to_le_bytes())
        {
            return Err(invalid());
        }
        let mut bank = Self {
            data,
            _file: file,
            attacks: Default::default(),
            hammer: [Sample::default(); KEYS],
            resonance: Default::default(),
            pedal: Default::default(),
        };
        let mut next = HEADER_SIZE + RECORD_SIZE * ENTRIES;
        let directory = bank.data.get(HEADER_SIZE..next).ok_or_else(invalid)?;
        for entry in directory.as_chunks::<RECORD_SIZE>().0 {
            let (kind, key, layer) = (entry[0], entry[1], usize::from(entry[2]));
            let offset = usize::try_from(u64::from_le_bytes(entry[4..12].try_into().unwrap()))
                .map_err(|_| invalid())?;
            let frames = u32::from_le_bytes(entry[12..16].try_into().unwrap()) as usize;
            if entry[3] != 0 || offset != next || frames < 4 {
                return Err(invalid());
            }
            next = frames
                .checked_mul(FRAME_BYTES)
                .and_then(|size| offset.checked_add(size))
                .filter(|&end| end <= bank.data.len())
                .ok_or_else(invalid)?;
            let root_index = key
                .checked_sub(MIN_KEY)
                .filter(|steps| steps % 3 == 0)
                .map(|steps| usize::from(steps / 3));
            let slot = match kind {
                0 => root_index.and_then(|root| bank.attacks.get_mut(root)?.get_mut(layer)),
                1 if layer == 0 => key
                    .checked_sub(MIN_KEY)
                    .and_then(|key| bank.hammer.get_mut(usize::from(key))),
                2 => root_index.and_then(|root| bank.resonance.get_mut(root)?.get_mut(layer)),
                3 => bank
                    .pedal
                    .get_mut(usize::from(key))
                    .and_then(|variants| variants.get_mut(layer)),
                _ => None,
            }
            .filter(|sample| sample.frames == 0)
            .ok_or_else(invalid)?;
            *slot = Sample {
                root: key,
                frames,
                offset,
            };
        }
        if next != bank.data.len() {
            return Err(invalid());
        }
        // Fault in the first part of every attack on the loader's thread. Note
        // tails stay file-backed and the bank is shared across all instances.
        for attack in bank.attacks.iter().flatten() {
            let end = attack.offset + attack.frames.min(3840) * FRAME_BYTES;
            for &byte in bank.data[attack.offset..end].iter().step_by(4096) {
                std::hint::black_box(byte);
            }
        }
        Ok(bank)
    }

    pub fn attack(&self, key: u8, velocity: u8) -> Sample {
        let layer = VELOCITY_TOP
            .partition_point(|&top| top < velocity)
            .min(LAYERS - 1);
        self.attacks[usize::from((key.clamp(MIN_KEY, MAX_KEY) - MIN_KEY + 1) / 3)][layer]
    }

    pub fn hammer(&self, key: u8) -> Sample {
        self.hammer[usize::from(key - MIN_KEY)]
    }

    pub fn resonance(&self, key: u8, layer: usize) -> Option<Sample> {
        self.resonance
            .get(usize::from((key - MIN_KEY + 1) / 3))
            .map(|samples| samples[layer])
    }

    pub fn pedal(&self, down: bool, alternate: bool) -> Sample {
        self.pedal[usize::from(down)][usize::from(alternate)]
    }

    #[inline]
    pub fn interpolate(&self, sample: Sample, phase: f64) -> Option<[f32; 2]> {
        let frame = phase as usize;
        if frame >= sample.frames - 1 {
            return None;
        }
        let position = sample.offset + frame * FRAME_BYTES;
        let pcm = &self.data[position..position + 2 * FRAME_BYTES];
        let value = |i| {
            i32::from_le_bytes([0, pcm[i], pcm[i + 1], pcm[i + 2]]) as f32 * (1.0 / 2_147_483_648.0)
        };
        let t = (phase - frame as f64) as f32;
        let (l, r) = (value(0), value(3));
        Some([l + (value(6) - l) * t, r + (value(9) - r) * t])
    }
}
