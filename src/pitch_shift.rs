//! Polyphonic pitch shifting with phase-locked spectral peak translation.
//!
//! A long window resolves the low guitar strings. Each spectral peak and its
//! neighbouring bins move together without compressing their local bandwidth;
//! shared, tracked phases retain the relationships between partials and avoid
//! the beating produced by independently moving bins. Centred FFT phases make
//! fractional-bin translation coherent. A bounded spectral-envelope correction
//! can retain brightness, and flux-driven phase resets protect new attacks.
//!
//! Quick analyzes 2048 frames and crops synthesis to 512 (1280-frame delay).
//! Live analyzes 4096 with the same crop (2304-frame delay); Detail retains the
//! full 4096-frame synthesis window. All storage and tables
//! are allocated before audio processing; a quality change resets the stream.
use crate::effects::{EffectSettings, PitchQuality};
use std::f64::consts::{PI, TAU};

pub const PITCH_LATENCY_FRAMES: usize = 4096;
const SIZE: usize = PITCH_LATENCY_FRAMES;
const BINS: usize = SIZE / 2 + 1;
const OUTPUT_SIZE: usize = SIZE * 2;

#[derive(Clone, Copy, Default)]
struct Complex {
    re: f64,
    im: f64,
}

impl Complex {
    fn power(self) -> f64 {
        self.re * self.re + self.im * self.im
    }
}

struct Channel {
    input: Vec<f64>,
    output: Vec<f64>,
    dry: Vec<f32>,
    phase: Vec<f64>,
    synthesis_phase: Vec<f64>,
    magnitude: Vec<f64>,
    owner: Vec<usize>,
    previous_energy: f64,
    initialized: bool,
    normalization: f64,
    attack_cooldown: usize,
}

impl Channel {
    fn new() -> Self {
        Self {
            input: vec![0.0; SIZE],
            output: vec![0.0; OUTPUT_SIZE],
            dry: vec![0.0; SIZE],
            phase: vec![0.0; BINS],
            synthesis_phase: vec![0.0; BINS],
            magnitude: vec![0.0; BINS],
            owner: (0..BINS).collect(),
            previous_energy: 0.0,
            initialized: false,
            normalization: 1.0,
            attack_cooldown: 0,
        }
    }

    fn reset(&mut self) {
        self.input.fill(0.0);
        self.output.fill(0.0);
        self.dry.fill(0.0);
        self.phase.fill(0.0);
        self.synthesis_phase.fill(0.0);
        self.magnitude.fill(0.0);
        for (index, owner) in self.owner.iter_mut().enumerate() {
            *owner = index;
        }
        self.previous_energy = 0.0;
        self.initialized = false;
        self.normalization = 1.0;
        self.attack_cooldown = 0;
    }
}

pub(crate) struct PitchShift {
    channels: [Channel; 2],
    fft: Vec<Complex>,
    shifted: Vec<Complex>,
    window: Vec<f64>,
    synthesis_window: Vec<f64>,
    bit_reverse: Vec<usize>,
    twiddles: Vec<Complex>,
    magnitude: Vec<f64>,
    phase: Vec<f64>,
    frequency: Vec<f64>,
    synthesis_phase: Vec<f64>,
    envelope: Vec<f64>,
    peaks: Vec<usize>,
    owners: Vec<usize>,
    input_cursor: usize,
    output_cursor: usize,
    hop_count: usize,
    dry_cursor: usize,
    sample_rate: u32,
    pitch: f64,
    ratio: f64,
    tone_preserve: f64,
    transient_protect: f64,
    output_gain: f64,
    current_gain: f64,
    mix: f64,
    current_mix: f64,
    smoothing: f64,
    quality: PitchQuality,
    size: usize,
    hop: usize,
    synthesis_size: usize,
    delay: usize,
}

impl PitchShift {
    pub(crate) fn new(rate: u32) -> Self {
        let rate = rate.max(1);
        let mut processor = Self {
            channels: [Channel::new(), Channel::new()],
            fft: vec![Complex::default(); SIZE],
            shifted: vec![Complex::default(); SIZE],
            window: (0..SIZE)
                .map(|i| 0.5 - 0.5 * (TAU * i as f64 / SIZE as f64).cos())
                .collect(),
            synthesis_window: vec![0.0; SIZE],
            bit_reverse: (0..SIZE)
                .map(|i| i.reverse_bits() >> (usize::BITS - 12))
                .collect(),
            twiddles: (0..SIZE / 2)
                .map(|i| {
                    let (sin, cos) = (-TAU * i as f64 / SIZE as f64).sin_cos();
                    Complex { re: cos, im: sin }
                })
                .collect(),
            magnitude: vec![0.0; BINS],
            phase: vec![0.0; BINS],
            frequency: vec![0.0; BINS],
            synthesis_phase: vec![0.0; BINS],
            envelope: vec![0.0; BINS],
            peaks: Vec::with_capacity(BINS),
            owners: vec![0; BINS],
            input_cursor: 0,
            output_cursor: 0,
            hop_count: 0,
            dry_cursor: 0,
            sample_rate: rate,
            pitch: -12.0,
            ratio: 0.5,
            tone_preserve: 0.65,
            transient_protect: 0.85,
            output_gain: 1.0,
            current_gain: 1.0,
            mix: 1.0,
            current_mix: 1.0,
            smoothing: (-1.0 / (rate as f64 * 0.005)).exp(),
            quality: PitchQuality::Live,
            size: PitchQuality::Live.analysis_frames(),
            hop: PitchQuality::Live.analysis_frames() / 16,
            synthesis_size: PitchQuality::Live.synthesis_frames(),
            delay: (PitchQuality::Live.analysis_frames() + PitchQuality::Live.synthesis_frames())
                / 2,
        };
        processor.prepare_tables();
        processor
    }

    pub(crate) fn update(&mut self, settings: &EffectSettings, rate: u32) {
        let EffectSettings::PitchShift {
            semitones,
            cents,
            tone_preserve,
            transient_protect,
            output_db,
            mix,
            quality,
        } = *settings
        else {
            return;
        };
        let rate = rate.max(1);
        let pitch = finite(semitones, -12.0).clamp(-24.0, 12.0) as f64
            + finite(cents, 0.0).clamp(-100.0, 100.0) as f64 / 100.0;
        let pitch = pitch.clamp(-24.0, 12.0);
        let mix = finite(mix, 1.0).clamp(0.0, 1.0) as f64;
        // A changed pitch is a new stream: discard queued material rather than
        // replaying the old note at the previous interval. Positive Mix and
        // output changes keep the same latency and are smoothed sample by sample.
        let reset = rate != self.sample_rate
            || (pitch - self.pitch).abs() > 1e-8
            || (mix == 0.0) != (self.mix == 0.0)
            || quality != self.quality;
        if quality != self.quality {
            self.quality = quality;
            self.size = quality.analysis_frames();
            self.hop = self.size / 16;
            self.synthesis_size = quality.synthesis_frames();
            self.delay = (self.size + self.synthesis_size) / 2;
            self.prepare_tables();
        }
        self.sample_rate = rate;
        self.pitch = pitch;
        self.ratio = (pitch / 12.0).exp2();
        self.tone_preserve = finite(tone_preserve, 0.65).clamp(0.0, 1.0) as f64;
        self.transient_protect = finite(transient_protect, 0.85).clamp(0.0, 1.0) as f64;
        self.output_gain = 10.0_f64.powf(finite(output_db, 0.0).clamp(-24.0, 12.0) as f64 / 20.0);
        self.mix = mix;
        self.smoothing = (-1.0 / (rate as f64 * 0.005)).exp();
        if reset {
            self.reset();
        }
    }

    pub(crate) fn latency_frames(&self) -> usize {
        if self.mix > 0.0 && self.pitch.abs() > 1e-8 {
            self.delay
        } else {
            0
        }
    }

    pub(crate) fn tail_seconds(&self, rate: u32) -> f64 {
        // A final analysis frame can contribute until two windows after the
        // final input. The renderer also removes the first latency window.
        if self.latency_frames() == 0 {
            0.0
        } else {
            (self.size + self.synthesis_size) as f64 / rate.max(1) as f64
        }
    }

    pub(crate) fn reset(&mut self) {
        for channel in &mut self.channels {
            channel.reset();
        }
        self.fft.fill(Complex::default());
        self.shifted.fill(Complex::default());
        self.magnitude.fill(0.0);
        self.phase.fill(0.0);
        self.frequency.fill(0.0);
        self.synthesis_phase.fill(0.0);
        self.envelope.fill(0.0);
        self.peaks.clear();
        self.input_cursor = 0;
        self.output_cursor = 0;
        self.hop_count = 0;
        self.dry_cursor = 0;
        self.current_mix = self.mix;
        self.current_gain = self.output_gain;
    }

    pub(crate) fn process(&mut self, frames: &mut [[f32; 2]]) {
        if self.mix == 0.0 {
            return;
        }
        if self.pitch.abs() <= 1e-8 {
            // Neutral pitch is useful as a gain stage and never incurs an FFT
            // delay. Its fully neutral state preserves the source bits exactly.
            if self.output_gain == 1.0 && self.current_gain == 1.0 {
                return;
            }
            for frame in frames {
                self.smooth();
                let gain = 1.0 + self.current_mix * (self.current_gain - 1.0);
                for sample in frame {
                    *sample = (finite(*sample, 0.0).clamp(-16.0, 16.0) as f64 * gain) as f32;
                }
            }
            return;
        }
        for frame in frames {
            self.smooth();
            for (channel, sample) in self.channels.iter_mut().zip(frame.iter_mut()) {
                let input = finite(*sample, 0.0).clamp(-16.0, 16.0);
                let dry = channel.dry[self.dry_cursor] as f64;
                channel.dry[self.dry_cursor] = input;
                channel.input[self.input_cursor] = input as f64;
                let wet = channel.output[self.output_cursor] * self.current_gain;
                channel.output[self.output_cursor] = 0.0;
                *sample = (dry + self.current_mix * (wet - dry)) as f32;
            }
            self.input_cursor = (self.input_cursor + 1) % self.size;
            self.dry_cursor = (self.dry_cursor + 1) % self.delay;
            self.output_cursor = (self.output_cursor + 1) % OUTPUT_SIZE;
            self.hop_count += 1;
            if self.hop_count == self.hop {
                self.hop_count = 0;
                self.process_hop();
            }
        }
    }

    fn smooth(&mut self) {
        self.current_mix = self.mix + self.smoothing * (self.current_mix - self.mix);
        self.current_gain =
            self.output_gain + self.smoothing * (self.current_gain - self.output_gain);
    }

    fn prepare_tables(&mut self) {
        let bits = self.size.trailing_zeros();
        for i in 0..self.size {
            self.window[i] = 0.5 - 0.5 * (TAU * i as f64 / self.size as f64).cos();
            self.bit_reverse[i] = i.reverse_bits() >> (usize::BITS - bits);
        }
        for i in 0..self.size / 2 {
            let (sin, cos) = (-TAU * i as f64 / self.size as f64).sin_cos();
            self.twiddles[i] = Complex { re: cos, im: sin };
        }
        // A short synthesis crop retains the longer FFT's frequency resolution
        // while reducing the lookahead from N to (N+L)/2. Normalize the product
        // of the centred analysis window and synthesis Hann at each hop phase.
        let start = (self.size - self.synthesis_size) / 2;
        for phase in 0..self.hop {
            let mut overlap = 0.0;
            for index in (phase..self.synthesis_size).step_by(self.hop) {
                let synthesis = 0.5 - 0.5 * (TAU * index as f64 / self.synthesis_size as f64).cos();
                overlap += self.window[start + index] * synthesis;
            }
            for index in (phase..self.synthesis_size).step_by(self.hop) {
                self.synthesis_window[index] = (0.5
                    - 0.5 * (TAU * index as f64 / self.synthesis_size as f64).cos())
                    / overlap.max(1e-30);
            }
        }
    }

    fn process_hop(&mut self) {
        let size = self.size;
        let hop = self.hop;
        let bins = size / 2 + 1;
        for channel in &mut self.channels {
            let mut input_energy = 0.0;
            let mut has_spectrum = false;
            for (i, bin) in self.fft[..size].iter_mut().enumerate() {
                let input = channel.input[(self.input_cursor + i) % size];
                input_energy += input * input;
                let windowed = input * self.window[i];
                has_spectrum |= windowed != 0.0;
                *bin = Complex { re: windowed, im: 0.0 };
            }
            // An isolated sample at the zero of the Hann window has raw energy
            // but no spectrum. A zero spectral envelope cannot supply a ratio.
            // The already queued overlap is left to drain.
            if !has_spectrum {
                channel.initialized = false;
                channel.magnitude.fill(0.0);
                channel.previous_energy = 0.0;
                channel.attack_cooldown = 0;
                continue;
            }
            fft(
                &mut self.fft[..size],
                &self.bit_reverse[..size],
                &self.twiddles[..size / 2],
                false,
            );
            let mut maximum: f64 = 0.0;
            let mut magnitude_sum = 0.0;
            let mut flux = 0.0;
            let mut source_power = 0.0;
            for k in 0..bins {
                let magnitude = self.fft[k].power().sqrt();
                // (-1)^k is the equivalent of centring the Fourier window.
                let phase = wrap(self.fft[k].im.atan2(self.fft[k].re) + PI * k as f64);
                let residual =
                    wrap(phase - channel.phase[k] - TAU * k as f64 * hop as f64 / size as f64);
                self.frequency[k] = (k as f64 + residual * size as f64 / (TAU * hop as f64))
                    .clamp(k as f64 - 1.0, k as f64 + 1.0);
                self.phase[k] = phase;
                self.magnitude[k] = magnitude;
                maximum = maximum.max(magnitude);
                magnitude_sum += magnitude;
                flux += (magnitude - channel.magnitude[k]).max(0.0);
                source_power += magnitude * magnitude;
            }
            self.peaks.clear();
            for k in 1..bins - 1 {
                if self.magnitude[k] >= self.magnitude[k - 1]
                    && self.magnitude[k] > self.magnitude[k + 1]
                    && self.magnitude[k] > maximum * 1e-5
                {
                    self.peaks.push(k);
                }
            }
            if self.peaks.is_empty() {
                self.peaks.push(
                    self.magnitude[..bins]
                        .iter()
                        .enumerate()
                        .max_by(|a, b| a.1.total_cmp(b.1))
                        .map(|(index, _)| index)
                        .unwrap_or(0),
                );
            }
            // Nearest peak ownership retains local spectral lobes. Previous
            // ownership supplies the phase when a bend moves a peak by a bin.
            let mut peak_index = 0;
            for k in 0..bins {
                while peak_index + 1 < self.peaks.len()
                    && k > (self.peaks[peak_index] + self.peaks[peak_index + 1]) / 2
                {
                    peak_index += 1;
                }
                self.owners[k] = self.peaks[peak_index];
            }
            let flux = flux / magnitude_sum.max(1e-30);
            let energy_rise = input_energy / channel.previous_energy.max(input_energy * 1e-5);
            // A new attack resets once, rather than repeatedly pulling the
            // phases toward the unchanged source pitch throughout its rise.
            channel.attack_cooldown = channel.attack_cooldown.saturating_sub(1);
            let attack = if energy_rise > 1.3 && flux > 0.28 && channel.attack_cooldown == 0 {
                channel.attack_cooldown = size / hop;
                ((flux - 0.2) / 0.4).clamp(0.0, 1.0) * self.transient_protect
            } else {
                0.0
            };
            if !channel.initialized {
                channel.attack_cooldown = size / hop;
            }
            for &peak in &self.peaks {
                let new_partial = !channel.initialized || channel.magnitude[peak] < maximum * 1e-6;
                if new_partial {
                    // There is no meaningful prior phase for a newly visible
                    // partial. A local log-parabolic estimate primes it without
                    // interpreting silence's arbitrary phase as a detuning.
                    if peak > 0 && peak + 1 < bins {
                        let left = self.magnitude[peak - 1].max(maximum * 1e-12).ln();
                        let centre = self.magnitude[peak].max(maximum * 1e-12).ln();
                        let right = self.magnitude[peak + 1].max(maximum * 1e-12).ln();
                        let denominator = left - 2.0 * centre + right;
                        let offset = if denominator.abs() > 1e-12 {
                            (0.5 * (left - right) / denominator).clamp(-0.5, 0.5)
                        } else {
                            0.0
                        };
                        self.frequency[peak] = peak as f64 + offset;
                    }
                }
                let old_peak = channel.owner[peak];
                let rotation = wrap(channel.synthesis_phase[old_peak] - channel.phase[old_peak]);
                let continued = self.phase[peak]
                    + rotation
                    + TAU * self.frequency[peak] * (self.ratio - 1.0) * hop as f64 / size as f64;
                self.synthesis_phase[peak] = if !new_partial {
                    wrap(continued + attack * wrap(self.phase[peak] - continued))
                } else {
                    self.phase[peak]
                };
            }
            // Smooth the power envelope over roughly sixteen bins (187 Hz at
            // 48 kHz). Harmonic fine structure remains in the translated lobes.
            let smoothing = (-1.0 / (16.0 * size as f64 / SIZE as f64)).exp();
            let floor = maximum * maximum * 1e-8;
            let mut envelope = self.magnitude[0].powi(2).max(floor);
            for (target, magnitude) in self.envelope[..bins]
                .iter_mut()
                .zip(&self.magnitude[..bins])
            {
                envelope = magnitude.powi(2).max(floor)
                    + smoothing * (envelope - magnitude.powi(2).max(floor));
                *target = envelope;
            }
            for target in self.envelope[..bins].iter_mut().rev() {
                envelope = *target + smoothing * (envelope - *target);
                *target = envelope;
            }
            self.shifted.fill(Complex::default());
            for k in 1..bins - 1 {
                let peak = self.owners[k];
                // Instantaneous peak frequency corrects both the target centre
                // and temporal phase; simply k*ratio would compress each lobe.
                let centre = self.frequency[peak].clamp(0.0, (bins - 1) as f64);
                let target = k as f64 + centre * (self.ratio - 1.0);
                if !(0.0..(bins - 1) as f64).contains(&target) {
                    continue;
                }
                let lower = target.floor() as usize;
                let fraction = target - lower as f64;
                let target_envelope =
                    self.envelope[lower] * (1.0 - fraction) + self.envelope[lower + 1] * fraction;
                let correction = (target_envelope / self.envelope[k].max(floor))
                    .powf(0.5 * self.tone_preserve)
                    .clamp(0.25, 4.0);
                let magnitude = self.magnitude[k] * correction;
                let phase = self.synthesis_phase[peak] + wrap(self.phase[k] - self.phase[peak]);
                let (sin, cos) = phase.sin_cos();
                for (destination, weight) in [(lower, 1.0 - fraction), (lower + 1, fraction)] {
                    let sign = if destination % 2 == 0 { 1.0 } else { -1.0 };
                    self.shifted[destination].re += magnitude * weight * cos * sign;
                    self.shifted[destination].im += magnitude * weight * sin * sign;
                }
            }
            let shifted_power = self.shifted[1..bins - 1]
                .iter()
                .map(|bin| bin.power())
                .sum::<f64>();
            let normalization = (source_power / shifted_power.max(1e-30))
                .sqrt()
                .clamp(0.25, 2.0);
            channel.normalization += 0.2 * (normalization - channel.normalization);
            self.shifted[0].im = 0.0;
            self.shifted[size / 2].im = 0.0;
            for k in 1..bins - 1 {
                self.shifted[size - k] = Complex {
                    re: self.shifted[k].re,
                    im: -self.shifted[k].im,
                };
            }
            fft(
                &mut self.shifted[..size],
                &self.bit_reverse[..size],
                &self.twiddles[..size / 2],
                true,
            );
            let start = (size - self.synthesis_size) / 2;
            for (i, bin) in self.shifted[start..start + self.synthesis_size]
                .iter()
                .enumerate()
            {
                let position = (self.output_cursor + i) % OUTPUT_SIZE;
                channel.output[position] +=
                    bin.re * self.synthesis_window[i] * channel.normalization;
            }
            channel.phase.copy_from_slice(&self.phase);
            channel
                .synthesis_phase
                .copy_from_slice(&self.synthesis_phase);
            channel.magnitude.copy_from_slice(&self.magnitude);
            channel.owner.copy_from_slice(&self.owners);
            channel.previous_energy = input_energy;
            channel.initialized = true;
        }
    }
}

fn finite(value: f32, fallback: f32) -> f32 {
    if value.is_finite() { value } else { fallback }
}

fn wrap(phase: f64) -> f64 {
    (phase + PI).rem_euclid(TAU) - PI
}

fn fft(data: &mut [Complex], reverse: &[usize], twiddles: &[Complex], inverse: bool) {
    let size = data.len();
    for (i, &j) in reverse.iter().enumerate() {
        if j > i {
            data.swap(i, j);
        }
    }
    let mut width = 2;
    while width <= size {
        let half = width / 2;
        let stride = size / width;
        for start in (0..size).step_by(width) {
            for j in 0..half {
                let mut twiddle = twiddles[j * stride];
                if inverse {
                    twiddle.im = -twiddle.im;
                }
                let odd = data[start + j + half];
                let product = Complex {
                    re: odd.re * twiddle.re - odd.im * twiddle.im,
                    im: odd.re * twiddle.im + odd.im * twiddle.re,
                };
                let even = data[start + j];
                data[start + j] = Complex {
                    re: even.re + product.re,
                    im: even.im + product.im,
                };
                data[start + j + half] = Complex {
                    re: even.re - product.re,
                    im: even.im - product.im,
                };
            }
        }
        width *= 2;
    }
    if inverse {
        for value in data {
            value.re /= size as f64;
            value.im /= size as f64;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    fn settings(semitones: f32, quality: PitchQuality) -> EffectSettings {
        EffectSettings::PitchShift {
            semitones,
            cents: 0.0,
            tone_preserve: 0.0,
            transient_protect: 0.85,
            output_db: 0.0,
            mix: 1.0,
            quality,
        }
    }

    fn sine(frequency: f64, frames: usize) -> Vec<[f32; 2]> {
        (0..frames)
            .map(|i| {
                let sample = (0.2 * (TAU * frequency * i as f64 / RATE as f64).sin()) as f32;
                [sample, sample]
            })
            .collect()
    }

    fn render(input: &[[f32; 2]], settings: EffectSettings) -> Vec<[f32; 2]> {
        let mut processor = PitchShift::new(RATE);
        processor.update(&settings, RATE);
        let delay = processor.latency_frames();
        let mut output = input.to_vec();
        output.resize(input.len() + delay * 2, [0.0; 2]);
        for block in output.chunks_mut(137) {
            processor.process(block);
        }
        output[delay..delay + input.len()].to_vec()
    }

    fn amplitude(samples: &[[f32; 2]], frequency: f64) -> f64 {
        let mut real = 0.0;
        let mut imag = 0.0;
        for (i, frame) in samples.iter().enumerate() {
            let phase = TAU * frequency * i as f64 / RATE as f64;
            real += frame[0] as f64 * phase.cos();
            imag += frame[0] as f64 * phase.sin();
        }
        real.hypot(imag) * 2.0 / samples.len() as f64
    }

    fn band_amplitude(samples: &[[f32; 2]], frequency: f64, radius: f64) -> f64 {
        let bin_width = RATE as f64 / samples.len() as f64;
        let first = ((frequency - radius) / bin_width).ceil().max(1.0) as usize;
        let last = ((frequency + radius) / bin_width).floor() as usize;
        (first..=last)
            .map(|bin| amplitude(samples, bin as f64 * bin_width).powi(2))
            .sum::<f64>()
            .sqrt()
    }

    #[test]
    fn octave_down_is_tuned_in_both_quality_modes_without_dry_note_leak() {
        let input = sine(440.0, 36_000);
        for quality in [
            PitchQuality::Quick,
            PitchQuality::Live,
            PitchQuality::Detail,
        ] {
            let output = render(&input, settings(-12.0, quality));
            let steady = &output[12_000..30_000];
            let wanted = amplitude(steady, 220.0);
            let dry = amplitude(steady, 440.0);
            let detuned = amplitude(steady, 224.0);
            eprintln!("{quality:?} 440→220 wanted={wanted:.6}, dry={dry:.6}, detuned={detuned:.6}");
            assert!(wanted > 0.12 && wanted < 0.28);
            assert!(dry < wanted * 0.025, "dry note leaks: {quality:?}");
            assert!(detuned < wanted * 0.24, "shifted note is off tune");
        }
    }

    #[test]
    fn low_e_string_retains_octave_down_fundamental() {
        let input = sine(82.41, 48_000);
        for quality in [
            PitchQuality::Quick,
            PitchQuality::Live,
            PitchQuality::Detail,
        ] {
            let output = render(&input, settings(-12.0, quality));
            let steady = &output[16_000..44_000];
            let wanted = amplitude(steady, 41.205);
            let dry = amplitude(steady, 82.41);
            eprintln!("{quality:?} E2→E1 wanted={wanted:.6}, dry={dry:.6}");
            assert!(wanted > 0.075, "low string vanishes: {quality:?}");
            assert!(dry < wanted * 0.08, "unshifted low note leaks");
        }
    }

    #[test]
    fn polyphonic_nonharmonic_notes_keep_their_separate_ratios() {
        let input: Vec<[f32; 2]> = (0..48_000)
            .map(|i| {
                let time = i as f64 / RATE as f64;
                let sample =
                    (0.13 * (TAU * 320.0 * time).sin() + 0.11 * (TAU * 470.0 * time).sin()) as f32;
                [sample; 2]
            })
            .collect();
        for quality in [
            PitchQuality::Quick,
            PitchQuality::Live,
            PitchQuality::Detail,
        ] {
            let output = render(&input, settings(-12.0, quality));
            let steady = &output[16_000..44_000];
            let first = amplitude(steady, 160.0);
            let second = amplitude(steady, 235.0);
            let leaked = amplitude(steady, 320.0).max(amplitude(steady, 470.0));
            eprintln!("{quality:?} chord160={first:.6} 235={second:.6} leak={leaked:.6}");
            assert!(
                first > 0.075 && second > 0.06,
                "chord note lost: {quality:?}"
            );
            assert!(leaked < first.min(second) * 0.08);
        }
    }

    #[test]
    fn low_guitar_power_chord_keeps_both_fundamentals_and_upper_detail() {
        let input: Vec<[f32; 2]> = (0..48_000)
            .map(|i| {
                let time = i as f64 / RATE as f64;
                let mut sample = 0.0;
                for (voice, frequency) in [82.406889, 123.470825].iter().enumerate() {
                    for harmonic in 1..=10 {
                        sample += 0.1 / (harmonic as f64).powf(1.2)
                            * (TAU * frequency * harmonic as f64 * time + voice as f64 * 0.7).sin();
                    }
                }
                [sample as f32; 2]
            })
            .collect();
        for quality in [PitchQuality::Live, PitchQuality::Detail] {
            let output = render(&input, settings(-12.0, quality));
            let steady = &output[12_000..44_000];
            // Closely spaced partials can modulate one another within the FFT
            // resolution. Check narrow frequency bands, not a phase-coherent
            // projection onto one infinite-duration sinusoid.
            let low_e = band_amplitude(steady, 41.2034445, 2.0);
            let low_b = band_amplitude(steady, 61.7354125, 2.0);
            let upper_e = band_amplitude(steady, 329.627556, 2.0);
            let upper_b = band_amplitude(steady, 432.1478875, 2.0);
            let off_pitch =
                band_amplitude(steady, 95.0, 2.0).max(band_amplitude(steady, 140.0, 2.0));
            eprintln!(
                "{quality:?} lowpower E={low_e:.6} B={low_b:.6} upperE={upper_e:.6} upperB={upper_b:.6}"
            );
            assert!(
                low_e > 0.035 && low_b > 0.035,
                "power chord root missing: {quality:?}"
            );
            assert!(
                upper_e > 0.003 && upper_b > 0.003,
                "upper chord detail missing: {quality:?}"
            );
            assert!(
                off_pitch < low_e.max(low_b) * 0.2,
                "off-pitch energy dominates the chord"
            );
        }
    }

    #[test]
    fn cropped_window_has_the_declared_delay_and_aligned_dry_mix() {
        for quality in [
            PitchQuality::Quick,
            PitchQuality::Live,
            PitchQuality::Detail,
        ] {
            let mut processor = PitchShift::new(RATE);
            processor.update(&settings(-12.0, quality), RATE);
            // Exercise the FFT path at unity internally to isolate window timing;
            // user-facing zero pitch intentionally takes the exact dry fast path.
            processor.ratio = 1.0;
            processor.transient_protect = 0.0;
            let delay = processor.latency_frames();
            assert_eq!(delay, quality.latency_frames());
            let input = sine(440.0, 12_000);
            let mut output = input.clone();
            output.resize(input.len() + delay * 2, [0.0; 2]);
            processor.process(&mut output);
            let error = input[4_000..10_000]
                .iter()
                .zip(&output[delay + 4_000..delay + 10_000])
                .map(|(dry, wet)| (dry[0] as f64 - wet[0] as f64).powi(2))
                .sum::<f64>();
            let rms_error = (error / 6_000.0).sqrt();
            eprintln!("cropped unity RMS error={rms_error:.8}");
            assert!(
                rms_error < 0.002,
                "cropped window delay or COLA normalization is wrong"
            );
            let mut half = settings(-12.0, quality);
            if let EffectSettings::PitchShift { mix, .. } = &mut half {
                *mix = 0.5;
            }
            let mut processor = PitchShift::new(RATE);
            processor.update(&half, RATE);
            processor.ratio = 1.0;
            let mut mixed = input.clone();
            mixed.resize(input.len() + delay * 2, [0.0; 2]);
            processor.process(&mut mixed);
            let mixed_error = input[4_000..10_000]
                .iter()
                .zip(&mixed[delay + 4_000..delay + 10_000])
                .map(|(dry, wet)| (dry[0] as f64 - wet[0] as f64).powi(2))
                .sum::<f64>();
            assert!((mixed_error / 6_000.0).sqrt() < 0.002);
        }
    }

    #[test]
    fn fractional_and_upward_intervals_have_correct_frequency() {
        let input = sine(300.0, 36_000);
        for semitones in [-24.0, -7.5, 7.0, 12.0] {
            let output = render(&input, settings(semitones, PitchQuality::Live));
            let expected = 300.0 * (semitones as f64 / 12.0).exp2();
            let wanted = amplitude(&output[12_000..32_000], expected);
            eprintln!("{semitones}st wanted{expected:.3}Hz amplitude={wanted:.6}");
            assert!(wanted > 0.075);
        }
    }

    #[test]
    fn bends_crossing_fft_bins_preserve_pitch_and_continuity() {
        let mut phase = 0.0;
        let mut reference = Vec::new();
        let input: Vec<[f32; 2]> = (0..48_000)
            .map(|i| {
                let frequency = 330.0 + 35.0 * (TAU * 4.0 * i as f64 / RATE as f64).sin();
                phase += TAU * frequency / RATE as f64;
                reference.push(phase * 0.5);
                [(0.2 * phase.sin()) as f32; 2]
            })
            .collect();
        for quality in [
            PitchQuality::Quick,
            PitchQuality::Live,
            PitchQuality::Detail,
        ] {
            let output = render(&input, settings(-12.0, quality));
            let mut real = 0.0;
            let mut imaginary = 0.0;
            for (frame, &phase) in output[12_000..44_000]
                .iter()
                .zip(&reference[12_000..44_000])
            {
                real += frame[0] as f64 * phase.cos();
                imaginary += frame[0] as f64 * phase.sin();
            }
            let coherent_amplitude = real.hypot(imaginary) * 2.0 / 32_000.0;
            let rms: Vec<f64> = output[12_000..44_000]
                .chunks(2_000)
                .map(|block| {
                    (block.iter().map(|x| (x[0] as f64).powi(2)).sum::<f64>() / block.len() as f64)
                        .sqrt()
                })
                .collect();
            let minimum = rms.iter().copied().fold(f64::INFINITY, f64::min);
            let maximum = rms.iter().copied().fold(0.0, f64::max);
            eprintln!(
                "{quality:?} bend coherent={coherent_amplitude:.6} rms range={minimum:.6}..{maximum:.6}"
            );
            assert!(
                coherent_amplitude > 0.12,
                "bend loses phase continuity: {quality:?}"
            );
            assert!(
                maximum / minimum < 1.3,
                "bin handover causes amplitude flutter"
            );
        }
    }

    #[test]
    fn attack_protection_preserves_a_shifted_pick_without_dry_note_blending() {
        let onset = 7_200;
        let input: Vec<[f32; 2]> = (0_usize..30_000)
            .map(|i| {
                let elapsed = i.saturating_sub(onset) as f64 / RATE as f64;
                let sample = if i >= onset {
                    0.3 * (1.0 - (-elapsed / 0.001).exp())
                        * (-elapsed / 0.16).exp()
                        * (TAU * 880.0 * elapsed).sin()
                } else {
                    0.0
                };
                [sample as f32; 2]
            })
            .collect();
        for quality in [
            PitchQuality::Quick,
            PitchQuality::Live,
            PitchQuality::Detail,
        ] {
            let mut protected = settings(-12.0, quality);
            if let EffectSettings::PitchShift {
                transient_protect, ..
            } = &mut protected
            {
                *transient_protect = 1.0;
            }
            let output = render(&input, protected);
            let attack_peak = output[onset..onset + 1_440]
                .iter()
                .map(|x| x[0].abs())
                .fold(0.0_f32, f32::max);
            let shifted = amplitude(&output[onset + 2_000..onset + 8_000], 440.0);
            let dry = amplitude(&output[onset + 2_000..onset + 8_000], 880.0);
            eprintln!("{quality:?} pick peak={attack_peak:.6} shifted={shifted:.6} dry={dry:.6}");
            assert!(attack_peak > 0.16, "pick gets flattened: {quality:?}");
            assert!(shifted > 0.08);
            assert!(
                dry < shifted * 0.08,
                "pick protection leaks the unshifted note"
            );
        }
    }

    #[test]
    fn neutral_and_zero_mix_are_exact_dry_with_zero_latency() {
        let mut input = vec![
            [0.0, -0.0],
            [0.1234567, -0.9876543],
            [f32::NAN, f32::INFINITY],
        ];
        let bits: Vec<_> = input
            .iter()
            .map(|x| [x[0].to_bits(), x[1].to_bits()])
            .collect();
        let mut processor = PitchShift::new(RATE);
        processor.update(&settings(0.0, PitchQuality::Live), RATE);
        processor.process(&mut input);
        assert_eq!(processor.latency_frames(), 0);
        assert_eq!(
            bits,
            input
                .iter()
                .map(|x| [x[0].to_bits(), x[1].to_bits()])
                .collect::<Vec<_>>()
        );
        let mut dry = settings(-12.0, PitchQuality::Detail);
        if let EffectSettings::PitchShift { mix, .. } = &mut dry {
            *mix = 0.0;
        }
        processor.update(&dry, RATE);
        processor.process(&mut input);
        assert_eq!(processor.latency_frames(), 0);
        assert_eq!(
            bits,
            input
                .iter()
                .map(|x| [x[0].to_bits(), x[1].to_bits()])
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn arbitrary_blocks_and_reset_are_bitwise_deterministic() {
        let input = sine(196.0, 8_000);
        for quality in [
            PitchQuality::Quick,
            PitchQuality::Live,
            PitchQuality::Detail,
        ] {
            let mut whole = PitchShift::new(RATE);
            whole.update(&settings(-7.0, quality), RATE);
            let mut expected = input.clone();
            whole.process(&mut expected);
            let mut fragmented = PitchShift::new(RATE);
            fragmented.update(&settings(-7.0, quality), RATE);
            let mut actual = input.clone();
            for chunk in actual.chunks_mut(17) {
                fragmented.process(chunk);
            }
            assert_eq!(actual, expected);
            assert!(
                actual
                    .iter()
                    .all(|frame| frame[0].to_bits() == frame[1].to_bits())
            );
            fragmented.reset();
            let mut after_reset = input.clone();
            fragmented.process(&mut after_reset);
            assert_eq!(after_reset, expected);
        }
    }

    #[test]
    fn stereo_channels_remain_independent() {
        for quality in [
            PitchQuality::Quick,
            PitchQuality::Live,
            PitchQuality::Detail,
        ] {
            let mut input = sine(320.0, 12_000);
            for frame in &mut input {
                frame[1] = 0.0;
            }
            let output = render(&input, settings(-12.0, quality));
            assert!(output.iter().all(|frame| frame[1] == 0.0));
            assert!(output.iter().any(|frame| frame[0].abs() > 0.05));
        }
    }

    #[test]
    fn exact_mute_drains_without_oscillator_tail_or_low_note_gate() {
        for quality in [
            PitchQuality::Quick,
            PitchQuality::Live,
            PitchQuality::Detail,
        ] {
            let mut processor = PitchShift::new(RATE);
            processor.update(&settings(-12.0, quality), RATE);
            let mut quiet = sine(220.0, 16_000);
            for frame in &mut quiet {
                for sample in frame {
                    *sample *= 1e-5;
                }
            }
            processor.process(&mut quiet);
            assert!(quiet[12_000..].iter().any(|frame| frame[0].abs() > 5e-7));
            let mut silence = vec![[0.0; 2]; quality.latency_frames() * 3];
            processor.process(&mut silence);
            assert!(
                silence[quality.latency_frames() * 2..]
                    .iter()
                    .all(|frame| *frame == [0.0; 2])
            );
        }
    }

    #[test]
    fn a_sample_at_the_hann_window_zero_cannot_poison_pitch_shift() {
        for quality in [PitchQuality::Quick, PitchQuality::Live, PitchQuality::Detail] {
            let mut processor = PitchShift::new(RATE);
            let mut preset = settings(-12.0, quality);
            if let EffectSettings::PitchShift { tone_preserve, .. } = &mut preset {
                *tone_preserve = 0.7;
            }
            processor.update(&preset, RATE);
            let size = quality.analysis_frames();
            let mut pulse = vec![[0.0; 2]; size * 3];
            pulse[0] = [0.5, -0.25];
            processor.process(&mut pulse);
            assert!(pulse.iter().flatten().all(|sample| sample.is_finite()), "{quality:?}");
            assert!(pulse[..2 * size].iter().any(|frame| frame[0].abs() > 1e-3));
            assert!(pulse[2 * size..].iter().all(|frame| *frame == [0.0; 2]));

            let mut next = sine(220.0, size * 3);
            processor.process(&mut next);
            assert!(next[2 * size..].iter().any(|frame| frame[0].abs() > 0.05));
        }
    }

    #[test]
    fn pitch_or_quality_changes_clear_old_notes_and_mix_changes_keep_latency() {
        let mut processor = PitchShift::new(RATE);
        processor.update(&settings(-12.0, PitchQuality::Live), RATE);
        let mut input = sine(440.0, 8_000);
        processor.process(&mut input);
        let mut half_mix = settings(-12.0, PitchQuality::Live);
        if let EffectSettings::PitchShift { mix, .. } = &mut half_mix {
            *mix = 0.5;
        }
        processor.update(&half_mix, RATE);
        assert_eq!(
            processor.latency_frames(),
            PitchQuality::Live.latency_frames()
        );
        processor.update(&settings(-7.0, PitchQuality::Detail), RATE);
        assert_eq!(processor.latency_frames(), 4096);
        let mut silence = vec![[0.0; 2]; 16_000];
        processor.process(&mut silence);
        assert!(silence.iter().all(|frame| *frame == [0.0; 2]));
    }

    #[test]
    fn invalid_parameters_and_samples_are_finite_at_rate_bounds() {
        for rate in [0, 1, 8_000, 48_000, 192_000, u32::MAX] {
            let mut processor = PitchShift::new(rate);
            let invalid = EffectSettings::PitchShift {
                semitones: f32::NAN,
                cents: f32::INFINITY,
                tone_preserve: -5.0,
                transient_protect: f32::NAN,
                output_db: f32::NEG_INFINITY,
                mix: f32::NAN,
                quality: PitchQuality::Live,
            };
            processor.update(&invalid, rate);
            let mut input = vec![[f32::NAN, f32::INFINITY]; 4_096];
            input[1] = [f32::MAX, f32::MIN];
            processor.process(&mut input);
            assert!(
                input
                    .iter()
                    .flatten()
                    .all(|sample| sample.is_finite() && sample.abs() < 128.0)
            );
        }
    }
}
