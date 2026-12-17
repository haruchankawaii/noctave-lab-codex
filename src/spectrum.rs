//! Spectrum taps are passive. Only a visible meter requests samples.
//! The UI owns FFT planning and all cross-track work.
use crate::effects::{EqBand, EqFilter};
use rustfft::{FftPlanner, num_complex::Complex32};
use std::sync::{
    Arc, Mutex, OnceLock, Weak,
    atomic::{AtomicU32, AtomicU64, Ordering::*},
};
use uuid::Uuid;

const N: usize = 8192;
pub const BINS: usize = 30;
pub type Power = [f32; BINS];
pub fn hz(i: usize) -> f32 {
    20. * 2f32.powf((i as f32 + 0.5) / 3.)
}
pub fn db(power: f32) -> f32 {
    10. * power.max(1e-12).log10()
}
pub fn sum(a: &Power) -> f32 {
    a.iter().sum()
}

#[derive(Default)]
pub struct Tap {
    samples: OnceLock<Box<[AtomicU64]>>,
    until: AtomicU64,
    cursor: AtomicU64,
    rate: AtomicU32,
}
type Registry = std::collections::HashMap<(Uuid, bool), Weak<Tap>>;
pub fn tap(id: Uuid, track: bool) -> Arc<Tap> {
    static MAP: OnceLock<Mutex<Registry>> = OnceLock::new();
    let mut map = MAP
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if let Some(t) = map.get(&(id, track)).and_then(Weak::upgrade) {
        return t;
    }
    if map.len() > 128 {
        map.retain(|_, t| t.strong_count() > 0)
    }
    let t = Arc::new(Tap::default());
    map.insert((id, track), Arc::downgrade(&t));
    t
}
impl Tap {
    pub fn rate_hz(&self) -> u32 {
        self.rate.load(Relaxed)
    }
    pub fn request(&self) -> u64 {
        self.samples
            .get_or_init(|| (0..N * 2).map(|_| AtomicU64::new(0)).collect());
        let at = self.cursor.load(Acquire);
        self.until
            .store(at + self.rate.load(Relaxed).max(48000) as u64, Release);
        at
    }
    pub fn send(&self, x: &[[f32; 2]], rate: u32) {
        let mut pos = self.cursor.load(Relaxed);
        if pos >= self.until.load(Acquire) {
            return;
        }
        let Some(buf) = self.samples.get() else {
            return;
        };
        for [l, r] in x {
            buf[pos as usize % (N * 2)]
                .store(l.to_bits() as u64 | ((r.to_bits() as u64) << 32), Relaxed);
            pos += 1;
        }
        self.rate.store(rate, Relaxed);
        self.cursor.store(pos, Release);
    }
}
#[derive(Clone, Default)]
pub struct Reading {
    pub levels: Power,
    pub trace: Vec<f32>,
    pub peak: f32,
    pub corr: f32,
    pub rate: u32,
    pub rms: f32,
}
pub struct Analyzer {
    plan: Arc<dyn rustfft::Fft<f32>>,
    window: Vec<f32>,
    data: Vec<Complex32>,
    scratch: Vec<Complex32>,
}
impl Default for Analyzer {
    fn default() -> Self {
        let plan = FftPlanner::new().plan_fft_forward(N);
        Self {
            window: (0..N)
                .map(|i| 0.5 - 0.5 * (i as f32 * std::f32::consts::TAU / N as f32).cos())
                .collect(),
            data: vec![Complex32::default(); N],
            scratch: vec![Complex32::default(); plan.get_inplace_scratch_len()],
            plan,
        }
    }
}
impl Analyzer {
    pub fn measure(&mut self, t: &Tap, previous: &mut u64, trace: bool) -> Option<Reading> {
        let end = t.request();
        let rate = t.rate.load(Relaxed);
        if rate == 0 || end < N as u64 || end <= *previous {
            return None;
        }
        let buf = t.samples.get()?;
        let (mut ll, mut rr, mut lr) = (0., 0., 0.);
        let mut out = Reading {
            rate,
            ..Default::default()
        };
        for i in 0..N {
            let bits = buf[(end as usize - N + i) % (N * 2)].load(Relaxed);
            let [l, r] = [bits as u32, (bits >> 32) as u32].map(|b| {
                let x = f32::from_bits(b);
                if x.is_finite() {
                    x.clamp(-64., 64.)
                } else {
                    0.
                }
            });
            ll += l * l;
            rr += r * r;
            lr += l * r;
            out.peak = out.peak.max(l.abs()).max(r.abs());
            self.data[i] = Complex32::new(l, r) * self.window[i];
        }
        if t.cursor.load(Acquire) > end + N as u64 {
            return None;
        }
        *previous = end;
        out.corr = (lr / (ll * rr).sqrt().max(1e-12)).clamp(-1., 1.);
        out.rms = (ll + rr) / (2 * N) as f32;
        // Packing L+jR gives stereo power by summing the mirrored bins.
        // This also preserves instruments whose sides are out of phase.
        self.plan
            .process_with_scratch(&mut self.data, &mut self.scratch);
        if trace {
            out.trace = vec![0.; 180]
        }
        for i in 1..N / 2 {
            let freq = i as f32 * rate as f32 / N as f32;
            if !(20.0..=20000.).contains(&freq) {
                continue;
            }
            let oct = (freq / 20.).log2();
            let power =
                (self.data[i].norm_sqr() + self.data[N - i].norm_sqr()) / ((N * N) as f32 * 0.75);
            out.levels[((oct * 3.) as usize).min(BINS - 1)] += power;
            if trace {
                out.trace[((oct * 18.) as usize).min(179)] += power;
            }
        }
        Some(out)
    }
}
#[derive(Clone, Default)]
pub struct Balance {
    pub source: Power,
    pub rest: Power,
    pub overlap: Power,
    pub count: usize,
    pub peak: f32,
}
impl Balance {
    pub fn push(&mut self, source: &Reading, other: &Power) -> bool {
        let a = sum(&source.levels);
        let b = sum(other);
        if a < 1e-8 || b < 1e-8 {
            return false;
        }
        self.peak = self.peak.max(source.peak);
        self.count += 1;
        for (i, &power) in other.iter().enumerate() {
            let x = source.levels[i] / a;
            let y = power / b;
            self.source[i] += x;
            self.rest[i] += y;
            // Accumulate simultaneous overlap, never two unrelated solo passages.
            self.overlap[i] += x.min(y);
        }
        true
    }
    pub fn suggest(&self, amount: f32, boost: bool) -> Vec<EqBand> {
        let n = self.count.max(1) as f32;
        let mut scores = Vec::new();
        for i in 0..BINS {
            let x = self.source[i] / n;
            let y = self.rest[i] / n;
            let overlap = self.overlap[i] / n;
            let ratio = db(x) - db(y);
            let score = if overlap > 0.018 && x > 0.022 && ratio < 9. {
                -(0.75 + overlap.sqrt() * 5. + (-ratio * 0.06).clamp(0., 0.75)).min(3.5)
            } else if boost
                && self.peak < 0.50
                && x > 0.055
                && ratio > 8.
                && overlap < 0.012
                && (4..25).contains(&i)
            {
                (0.4 + x.sqrt()).min(1.2)
            } else {
                continue;
            };
            scores.push((i, score));
        }
        scores.sort_by(|a, b| b.1.abs().total_cmp(&a.1.abs()));
        let mut picked: Vec<usize> = Vec::new();
        let mut out = vec![];
        for (i, gain) in scores {
            if picked.iter().any(|j| j.abs_diff(i) < 3) {
                continue;
            }
            if gain > 0. && (out.is_empty() || out.iter().any(|a: &EqBand| a.gain_db > 0.)) {
                continue;
            }
            if gain < 0. && out.len() >= 3 {
                continue;
            }
            picked.push(i);
            out.push(EqBand {
                enabled: true,
                filter: EqFilter::Bell,
                frequency_hz: hz(i),
                gain_db: gain * amount.clamp(0., 1.),
                q: 1.65,
            });
        }
        out
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn read(h: f32) -> Reading {
        let t = Tap::default();
        t.request();
        let mut x = vec![[0.; 2]; N];
        for (i, v) in x.iter_mut().enumerate() {
            let l = 0.3 * (i as f32 * std::f32::consts::TAU * h / 48000.).sin();
            *v = [l, -l];
        }
        t.send(&x, 48000);
        let mut last = 0;
        let mut a = Analyzer::default();
        let r = a.measure(&t, &mut last, true).unwrap();
        assert!(a.measure(&t, &mut last, true).is_none());
        r
    }
    #[test]
    fn stereo_power_and_masking_respond_to_actual_overlap() {
        let a = read(1000.);
        let b = read(80.);
        assert!((sum(&a.levels) - 0.045).abs() < 0.0001 && a.corr < -0.999);
        let mut analysis = Balance::default();
        assert!(!analysis.push(&a, &[0.; BINS]));
        analysis.push(&a, &b.levels);
        analysis.push(&b, &a.levels);
        assert!(analysis.suggest(1., true).is_empty());
        for _ in 0..8 {
            analysis.push(&a, &a.levels);
        }
        let bands = analysis.suggest(1., true);
        assert_eq!(bands.len(), 1);
        assert!(
            (bands[0].frequency_hz - 1000.).abs() < 110. && (-3.5..0.).contains(&bands[0].gain_db)
        );
    }
    #[test]
    fn auto_correct_only_boosts_when_headroom_and_overlap_allow() {
        let mut a = read(170.);
        a.levels[14] = 0.025;
        let mut test = Balance::default();
        test.push(&a, &read(170.).levels);
        assert!(test.suggest(1., true).iter().any(|b| b.gain_db > 0.));
        test.peak = 0.97;
        assert!(test.suggest(1., true).iter().all(|b| b.gain_db < 0.));
    }
}
