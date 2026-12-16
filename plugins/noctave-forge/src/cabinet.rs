//! The first 128 taps run directly. Subsequent partitions run one block
//! ahead using overlap-add. No audio is held back to fill the FFT.
use crate::{Assets, files::resample};
use rustfft::{Fft, FftPlanner, num_complex::Complex32 as Bin};
use std::sync::{Arc, Mutex, OnceLock};
const B: usize = 128;
const L: usize = B * 2;
const ZERO: Bin = Bin { re: 0., im: 0. };
pub(crate) struct Kernel {
    first: [f32; B],
    tail: Vec<[Bin; L]>,
}
impl Kernel {
    fn make(taps: &[f32], fft: &dyn Fft<f32>) -> Self {
        let mut first = [0.; B];
        for (k, &v) in first.iter_mut().zip(taps) {
            *k = v
        }
        let tail = taps
            .chunks(B)
            .skip(1)
            .map(|chunk| {
                let mut z = [ZERO; L];
                for (out, x) in z.iter_mut().zip(chunk) {
                    out.re = x / L as f32
                }
                fft.process(&mut z);
                z
            })
            .collect();
        Self { first, tail }
    }
}
pub(crate) struct Stock {
    rate: f32,
    fft: Arc<dyn Fft<f32>>,
    inv: Arc<dyn Fft<f32>>,
    bank: Vec<Kernel>,
}
impl Stock {
    pub(crate) fn get(rate: f32) -> Arc<Self> {
        static LAST: OnceLock<Mutex<Option<Arc<Stock>>>> = OnceLock::new();
        let mut slot = LAST
            .get_or_init(Default::default)
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if let Some(s) = slot.as_ref().filter(|s| s.rate == rate) {
            return s.clone();
        }
        let mut plan = FftPlanner::new();
        let fft = plan.plan_fft_forward(L);
        let inv = plan.plan_fft_inverse(L);
        let bank = include_bytes!("../cabs.bin")
            .chunks_exact(4 * 768)
            .chain(include_bytes!("../library/emerald.bin").chunks_exact(4 * 2048))
            .map(|data| {
                let a: Vec<_> = data
                    .chunks_exact(4)
                    .map(|v| f32::from_le_bytes(v.try_into().unwrap()))
                    .collect();
                let mut h = resample(&a, 48000., rate);
                for t in &mut h {
                    *t *= 48000. / rate
                }
                Kernel::make(&h, fft.as_ref())
            })
            .collect();
        let s = Arc::new(Self {
            rate,
            fft,
            inv,
            bank,
        });
        *slot = Some(s.clone());
        s
    }
}
type Custom = [Option<[Kernel; 2]>; 2];
pub(crate) struct Cabs {
    pub stock: Arc<Stock>,
    custom: Custom,
}
impl Cabs {
    pub fn new(rate: f32, assets: &Assets) -> Result<Self, String> {
        let stock = Stock::get(rate);
        let mut custom = [None, None];
        for (k, slot) in assets.ir.iter().enumerate() {
            let Some(file) = slot else { continue };
            let wave = file.ir()?;
            // Linked energy normalization leaves the inter-channel balance and
            // arrival time untouched, including deliberate leading silence.
            let energy = wave
                .sides
                .iter()
                .map(|a| a.iter().map(|x| x * x).sum::<f32>().sqrt())
                .fold(0f32, f32::max);
            let level =
                0.394 / energy.max(1e-8) * (wave.rate as f32 / 48000.).sqrt() * 48000. / rate;
            custom[k] = Some(wave.sides.each_ref().map(|v| {
                let mut taps = resample(v, wave.rate as f32, rate);
                for t in &mut taps {
                    *t *= level
                }
                Kernel::make(&taps, stock.fft.as_ref())
            }));
        }
        Ok(Self { stock, custom })
    }
    pub(crate) fn kernel(
        &self,
        cab: usize,
        source: usize,
        b: usize,
        ch: usize,
    ) -> Option<(usize, &Kernel)> {
        match source {
            1..=6 => Some((source + 32, &self.stock.bank[14 + source])),
            7 if self.custom[b].is_some() => Some((39, &self.custom[b].as_ref()?[ch])),
            _ if cab < 15 => Some((cab, &self.stock.bank[cab])),
            _ => None,
        }
    }
}
pub(crate) struct Convolver {
    block: [f32; B],
    overlap: [f32; B],
    rendered: [f32; B],
    history: Vec<[Bin; L]>,
    scratch: Vec<Bin>,
    cursor: usize,
    write: usize,
    filled: usize,
    id: usize,
}
impl Convolver {
    pub fn new(rate: f32) -> Self {
        let stock = Stock::get(rate);
        Self {
            block: [0.; B],
            overlap: [0.; B],
            rendered: [0.; B],
            history: vec![[ZERO; L]; (rate as usize / 4).div_ceil(B) + 2],
            scratch: vec![
                ZERO;
                stock
                    .fft
                    .get_inplace_scratch_len()
                    .max(stock.inv.get_inplace_scratch_len())
            ],
            cursor: 0,
            write: 0,
            filled: 0,
            id: usize::MAX,
        }
    }
    pub fn reset(&mut self) {
        self.block.fill(0.);
        self.overlap.fill(0.);
        self.rendered.fill(0.);
        self.cursor = 0;
        self.filled = 0;
        self.write = 0;
        self.id = usize::MAX;
    }
    pub fn active(&self) -> bool {
        self.id != usize::MAX
    }
    pub fn run(&mut self, key: usize, k: &Kernel, s: &Stock, recent: &[f32]) -> f32 {
        if self.id != key {
            self.reset();
            self.id = key;
        }
        let mut acc = [0.; 8];
        for (x, a) in recent.chunks_exact(8).zip(k.first.chunks_exact(8)) {
            for j in 0..8 {
                acc[j] += x[j] * a[j];
            }
        }
        let y = acc.iter().sum::<f32>() + self.rendered[self.cursor];
        self.block[self.cursor] = recent[0];
        self.cursor += 1;
        if self.cursor == B {
            self.cursor = 0;
            if !k.tail.is_empty() {
                self.advance(k, s)
            }
        }
        y
    }
    fn advance(&mut self, k: &Kernel, s: &Stock) {
        let slot = &mut self.history[self.write];
        slot.fill(ZERO);
        for (z, &x) in slot.iter_mut().zip(&self.block) {
            z.re = x;
        }
        s.fft.process_with_scratch(slot, &mut self.scratch);
        self.filled = (self.filled + 1).min(self.history.len());
        let mut sum = [ZERO; L];
        let mut index = self.write;
        for part in k.tail.iter().take(self.filled) {
            let prev = &self.history[index];
            // The negative frequencies of real input are conjugate pairs.
            for i in 0..=B {
                sum[i] += prev[i] * part[i];
            }
            index = if index == 0 {
                self.history.len() - 1
            } else {
                index - 1
            };
        }
        for i in 1..B {
            sum[L - i] = sum[i].conj()
        }
        s.inv.process_with_scratch(&mut sum, &mut self.scratch);
        for i in 0..B {
            self.rendered[i] = sum[i].re + self.overlap[i];
            self.overlap[i] = sum[B + i].re;
        }
        self.write = (self.write + 1) % self.history.len();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tail_matches_direct_fir_even_across_wrap() {
        let stock = Stock::get(8000.);
        for n in [1, 127, 128, 129, 255, 769, 1999] {
            let taps: Vec<_> = (0..n).map(|i| (i as f32 * 0.731).cos() * 0.02).collect();
            let k = Kernel::make(&taps, stock.fft.as_ref());
            let mut c = Convolver::new(8000.);
            let x: Vec<_> = (0..5100).map(|i| (i as f32 * 0.142).sin() * 0.7).collect();
            let mut recent = [0.; B];
            for i in 0..x.len() {
                recent.rotate_right(1);
                recent[0] = x[i];
                let out = c.run(0, &k, &stock, &recent);
                let reference: f32 = x[..=i].iter().rev().zip(&taps).map(|(a, h)| a * h).sum();
                assert!((out - reference).abs() < 0.00001, "{n} samples, frame {i}");
            }
        }
    }
}
