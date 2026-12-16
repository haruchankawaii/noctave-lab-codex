//! Audio thread publishes only bounded meter snapshots. FFTs, WAV reads
//! and profile fitting happen outside the rendering callback.
use crate::*;
use rustfft::{FftPlanner, num_complex::Complex32};
use std::collections::HashMap;
use std::sync::{
    Arc, Mutex, OnceLock, Weak,
    atomic::{AtomicU32, AtomicU64, Ordering::*},
};
const WINDOW: usize = 4096;
const LEVELS: usize = 512;
pub const BANDS: [f32; 10] = [
    80., 140., 250., 450., 800., 1400., 2500., 4400., 7200., 11000.,
];
pub struct Monitor {
    peak: [AtomicU32; 3],
    rate: AtomicU32,
    position: AtomicU64,
    signal: [AtomicU32; WINDOW],
    levels: [AtomicU32; LEVELS],
    chunks: AtomicU64,
    pub(crate) audition: AtomicU32,
    pub(crate) learn: AtomicU64,
}
impl Default for Monitor {
    fn default() -> Self {
        Self {
            peak: Default::default(),
            rate: AtomicU32::new(48000),
            position: Default::default(),
            signal: std::array::from_fn(|_| AtomicU32::new(0)),
            levels: std::array::from_fn(|_| AtomicU32::new(0)),
            chunks: Default::default(),
            audition: Default::default(),
            learn: Default::default(),
        }
    }
}
/// Effect UUIDs identify native editor/renderer pairs. No registry lookup
/// or reference counting occurs while rendering.
static MAP: OnceLock<Mutex<HashMap<u128, Weak<Monitor>>>> = OnceLock::new();
pub(crate) fn connected(id: u128) -> Option<Arc<Monitor>> {
    MAP.get()?.lock().ok()?.get(&id)?.upgrade()
}
pub fn monitor(id: u128) -> Arc<Monitor> {
    let mut map = MAP
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if let Some(m) = map.get(&id).and_then(Weak::upgrade) {
        return m;
    }
    map.retain(|_, m| m.strong_count() > 0);
    let m = Arc::new(Monitor::default());
    map.insert(id, Arc::downgrade(&m));
    m
}
#[derive(Default)]
pub(crate) struct Writer {
    count: u32,
    level: f32,
}
impl Writer {
    pub(crate) fn send(
        &mut self,
        mon: &Monitor,
        r: f32,
        raw: &[[f32; 2]],
        out: &[[f32; 2]],
        reduction: f32,
    ) {
        let mut peaks = [0f32, 0., reduction];
        mon.rate.store(r as u32, Relaxed);
        let mut n = mon.position.load(Relaxed);
        for (x, y) in raw.iter().zip(out) {
            let a = x[0].abs().max(x[1].abs());
            peaks[0] = peaks[0].max(a);
            peaks[1] = peaks[1].max(y[0].abs()).max(y[1].abs());
            mon.signal[n as usize % WINDOW].store((0.5 * (y[0] + y[1])).to_bits(), Relaxed);
            n += 1;
            self.level = self.level.max(a);
            self.count += 1;
            if self.count >= r as u32 / 100 {
                let i = mon.chunks.load(Relaxed);
                mon.levels[i as usize % LEVELS].store(self.level.to_bits(), Relaxed);
                mon.chunks.store(i + 1, Release);
                self.count = 0;
                self.level = 0.;
            }
        }
        mon.position.store(n, Release);
        for (a, b) in mon.peak.iter().zip(peaks) {
            a.fetch_max(b.to_bits(), Relaxed);
        }
    }
}
impl Monitor {
    pub fn peaks(&self) -> [f32; 3] {
        std::array::from_fn(|i| f32::from_bits(self.peak[i].swap(0, Relaxed)))
    }
    pub fn chunks(&self) -> u64 {
        self.chunks.load(Acquire)
    }
    pub fn rate(&self) -> u32 {
        self.rate.load(Relaxed)
    }
    pub fn calibrate(&self, start: u64) -> Result<Calibration, String> {
        let end = self.chunks();
        if end.saturating_sub(start) < 100 {
            return Err("Play for at least one second".into());
        }
        let values = (start.max(end.saturating_sub(LEVELS as u64))..end)
            .map(|i| f32::from_bits(self.levels[i as usize % LEVELS].load(Relaxed)))
            .collect();
        calibration(values)
    }
    pub(crate) fn spectrum(&self) -> [f32; 64] {
        let pos = self.position.load(Acquire);
        let src: Vec<_> = (0..WINDOW)
            .map(|i| f32::from_bits(self.signal[(pos as usize + i) % WINDOW].load(Relaxed)))
            .collect();
        let data = spectrum(&src);
        let r = self.rate() as f32;
        std::array::from_fn(|i| {
            let edge = |j| {
                ((40. * 400f32.powf(j as f32 / 64.) * WINDOW as f32 / r).round() as usize)
                    .clamp(1, WINDOW / 2)
            };
            let a = edge(i);
            let b = edge(i + 1).max(a + 1);
            let v = data[a..b].iter().map(|v| v.norm_sqr()).fold(0f32, f32::max);
            db(v.sqrt() * 4. / WINDOW as f32)
        })
    }
}
pub(crate) fn db(v: f32) -> f32 {
    20. * v.max(1e-6).log10()
}
#[derive(Clone, Copy, Debug)]
pub struct Calibration {
    pub trim: f32,
    pub gate: Option<f32>,
    pub peak: f32,
}
impl Calibration {
    pub fn apply(self, p: &mut Patch) {
        p.put(10, self.trim);
        if let Some(gate) = self.gate {
            p.put(11, gate)
        }
    }
}
fn calibration(mut peaks: Vec<f32>) -> Result<Calibration, String> {
    if peaks.len() < 20 {
        return Err("Use a longer DI".into());
    }
    peaks.sort_by(f32::total_cmp);
    let max = db(*peaks.last().unwrap());
    let playing = db(peaks[peaks.len() * 98 / 100]);
    if playing < -60. {
        return Err("No clear guitar signal".into());
    }
    if max >= -0.05 {
        return Err("DI near clipping · reduce interface gain".into());
    }
    let trim = (-12. - playing).min(-6. - max).clamp(-24., 18.);
    let noise = db(peaks[peaks.len() / 12]);
    let gate =
        (noise < playing - 24. && noise < -43.).then(|| (noise + trim + 8.).clamp(-85., -42.));
    Ok(Calibration {
        trim,
        gate,
        peak: max,
    })
}
pub fn calibrate_di(samples: &[[f32; 2]], rate: u32) -> Result<Calibration, String> {
    calibration(
        samples
            .chunks((rate as usize / 100).max(1))
            .map(|v| v.iter().flatten().map(|x| x.abs()).fold(0., f32::max))
            .collect(),
    )
}
fn spectrum(data: &[f32]) -> Vec<Complex32> {
    static FFT: OnceLock<Arc<dyn rustfft::Fft<f32>>> = OnceLock::new();
    let fft = FFT.get_or_init(|| FftPlanner::new().plan_fft_forward(WINDOW));
    let mut x = vec![Complex32::ZERO; WINDOW];
    for (j, (a, &v)) in x.iter_mut().zip(data).enumerate() {
        a.re = v * (0.5 - 0.5 * (std::f32::consts::TAU * j as f32 / WINDOW as f32).cos());
    }
    fft.process(&mut x);
    x
}
#[derive(Clone, Debug)]
pub struct Profile {
    pub bands: [f32; 10],
}
impl Profile {
    pub fn wav(path: &std::path::Path) -> Result<Self, String> {
        let bytes = files::read_limited(path, 128 << 20)?;
        let wav = files::wave(&bytes, 45.)?;
        let frames: Vec<_> = wav.sides[0]
            .iter()
            .zip(&wav.sides[1])
            .map(|(&a, &b)| [a, b])
            .collect();
        Self::measure(&frames, wav.rate)
    }
    pub fn measure(input: &[[f32; 2]], rate: u32) -> Result<Self, String> {
        if input.len() < (rate / 6) as usize || rate < 8000 {
            return Err("Select a longer guitar phrase".into());
        }
        let mut bins = [0f64; WINDOW / 2];
        let len = input.len();
        for frame in (0..len).step_by((len / 240).max(WINDOW / 2)) {
            let chunk = &input[frame..(frame + WINDOW).min(len)];
            for ch in 0..2 {
                let data: Vec<f32> = chunk.iter().map(|v| v[ch]).collect();
                let s = spectrum(&data);
                for (a, z) in bins.iter_mut().zip(s) {
                    *a += z.norm_sqr() as f64
                }
            }
        }
        if !bins.iter().all(|x| x.is_finite()) || bins.iter().sum::<f64>() < 0.001 {
            return Err("No measurable guitar signal".into());
        }
        let mut bands = BANDS.map(|f| {
            let mut sum = 0.;
            let mut weight = 0.;
            for (j, b) in bins.iter().enumerate().skip(1) {
                let hz = j as f64 * rate as f64 / WINDOW as f64;
                let d = (hz / f as f64).log2();
                let w = (-0.5 * (d / 0.39).powi(2)).exp();
                sum += w * b;
                weight += w;
            }
            (10. * (sum / weight.max(1e-9)).max(1e-16).log10()) as f32
        });
        let mean = bands[1..8].iter().sum::<f32>() / 7.;
        for v in &mut bands {
            *v -= mean
        }
        Ok(Self { bands })
    }
    pub fn curve(&self, target: &Self) -> [f32; 10] {
        // Attenuate poorly supported bins, then compensate for the overlap
        // between neighbouring bell filters. Ignore the reference loudness.
        let mut v = [0.; 10];
        for (i, x) in v.iter_mut().enumerate() {
            let conf = ((self.bands[i].min(target.bands[i]) + 50.) / 22.).clamp(0., 1.);
            *x = (target.bands[i] - self.bands[i]).clamp(-15., 15.) * conf;
        }
        std::array::from_fn(|i| {
            let left = v[i.saturating_sub(1)];
            let right = v[(i + 1).min(9)];
            (0.62 * v[i] + 0.048 * (left + right)).clamp(-9., 9.)
        })
    }
}
#[derive(Clone, Copy, Default)]
struct Bell {
    coeff: [f32; 5],
    mem: [[f32; 2]; 2],
}
#[derive(Default)]
pub(crate) struct Correction {
    bands: [Bell; 10],
    counter: usize,
    active: bool,
    prev: [f32; 10],
}
impl Correction {
    pub(crate) fn process(&mut self, x: &mut [f32; 2], q: &Patch, r: f32) {
        if q.0[MATCH] <= 0.00001 {
            if self.active {
                *self = Self::default()
            }
            return;
        }
        self.active = true;
        if self.counter == 0 {
            for (i, b) in self.bands.iter_mut().enumerate() {
                let gain = q.v(EQ + i) * q.0[MATCH];
                if gain == self.prev[i] && b.coeff[0] != 0. {
                    continue;
                }
                self.prev[i] = gain;
                let a = 10f32.powf(gain / 40.);
                let w = std::f32::consts::TAU * BANDS[i].min(r * 0.46) / r;
                let alpha = w.sin() / 3.;
                let scale = (1. + alpha / a).recip();
                b.coeff = [
                    (1. + alpha * a) * scale,
                    -2. * w.cos() * scale,
                    (1. - alpha * a) * scale,
                    -2. * w.cos() * scale,
                    (1. - alpha / a) * scale,
                ];
            }
        }
        self.counter = (self.counter + 1) % 32;
        for (i, b) in self.bands.iter_mut().enumerate() {
            if BANDS[i] >= r * 0.48 {
                continue;
            }
            let [a0, a1, a2, b1, b2] = b.coeff;
            for (v, m) in x.iter_mut().zip(&mut b.mem) {
                let y = a0 * *v + m[0];
                m[0] = a1 * *v - b1 * y + m[1];
                m[1] = a2 * *v - b2 * y;
                *v = y;
            }
        }
    }
}
