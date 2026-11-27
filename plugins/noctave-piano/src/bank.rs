use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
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
pub const FRAME_BYTES: usize = 6;
pub const PAGE_FRAMES: usize = 8_192;
pub const PREFIX_FRAMES: usize = PAGE_FRAMES * 2;
// The original SFZ velocity boundaries correspond to actual recorded attacks.
const VELOCITY_TOP: [u8; LAYERS] = [
    26, 34, 36, 43, 46, 50, 56, 64, 72, 80, 88, 96, 104, 112, 120, 127,
];

#[derive(Clone, Copy, Default)]
pub struct Sample {
    pub root: u8,
    pub frames: usize,
    pub offset: usize,
    prefix: usize,
    pub calibration: f32,
}

pub struct Bank {
    file: Mutex<File>,
    prefixes: Vec<u8>,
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
        let mut file = options.open(path)?;
        let length = file.metadata()?.len();
        let invalid = || {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "Invalid or incomplete Concert Grand.pcm",
            )
        };
        let mut header = [0; HEADER_SIZE];
        file.read_exact(&mut header)?;
        if &header[..8] != b"NCTPNO01"
            || header[8..12] != 48_000_u32.to_le_bytes()
            || header[12..16] != (ENTRIES as u32).to_le_bytes()
        {
            return Err(invalid());
        }
        let mut directory = vec![0; RECORD_SIZE * ENTRIES];
        file.read_exact(&mut directory)?;
        let mut bank = Self {
            file: Mutex::new(file),
            prefixes: Vec::new(),
            attacks: Default::default(),
            hammer: [Sample::default(); KEYS],
            resonance: Default::default(),
            pedal: Default::default(),
        };
        let mut next = HEADER_SIZE + RECORD_SIZE * ENTRIES;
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
                .filter(|&end| end as u64 <= length)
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
                prefix: 0,
                calibration: 1.0,
            };
        }
        if next as u64 != length {
            return Err(invalid());
        }
        let samples: Vec<_> = bank
            .attacks
            .iter_mut()
            .flatten()
            .chain(bank.hammer.iter_mut())
            .chain(
                bank.resonance
                    .iter_mut()
                    .flatten()
                    .filter(|sample| sample.frames > 0),
            )
            .chain(bank.pedal.iter_mut().flatten())
            .collect();
        let bytes = |sample: &Sample| sample.frames.min(PREFIX_FRAMES + 1) * FRAME_BYTES;
        let size = samples.iter().map(|sample| bytes(sample)).sum();
        bank.prefixes = vec![0; size];
        let file = bank.file.get_mut().unwrap();
        let mut position = 0;
        for sample in samples {
            sample.prefix = position;
            let end = position + bytes(sample);
            file.seek(SeekFrom::Start(sample.offset as u64))?;
            file.read_exact(&mut bank.prefixes[position..end])?;
            position = end;
        }
        for layers in &mut bank.attacks {
            let powers = layers.each_ref().map(|sample| {
                let frames = sample.frames.min(5_760);
                let data = &bank.prefixes[sample.prefix..sample.prefix + frames * FRAME_BYTES];
                let sum: f32 = data
                    .as_chunks::<6>()
                    .0
                    .iter()
                    .map(|frame| decode_pcm(frame, 0).powi(2) + decode_pcm(frame, 3).powi(2))
                    .sum();
                (sum / (2 * frames) as f32).sqrt()
            });
            let reference = powers[LAYERS - 1].max(0.0001);
            for (sample, power) in layers.iter_mut().zip(powers) {
                sample.calibration = (reference / power.max(0.0001)).clamp(0.13, 48.0);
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

    pub fn read_page(&self, offset: usize, bytes: &mut [u8]) -> io::Result<()> {
        let mut file = self
            .file
            .lock()
            .map_err(|_| io::Error::other("Piano bank interrupted"))?;
        file.seek(SeekFrom::Start(offset as u64))?;
        file.read_exact(bytes)
    }

    #[inline]
    pub fn prefix(&self, sample: Sample, frame: usize, fraction: f32) -> [f32; 2] {
        interpolate(&self.prefixes[sample.prefix..], frame, fraction)
    }
}

#[inline]
pub fn interpolate(bytes: &[u8], frame: usize, t: f32) -> [f32; 2] {
    let position = frame * FRAME_BYTES;
    let value = |i| decode_pcm(bytes, position + i);
    let (l, r) = (value(0), value(3));
    [l + (value(6) - l) * t, r + (value(9) - r) * t]
}

#[inline]
fn decode_pcm(bytes: &[u8], i: usize) -> f32 {
    i32::from_le_bytes([0, bytes[i], bytes[i + 1], bytes[i + 2]]) as f32 * (1.0 / 2_147_483_648.0)
}
