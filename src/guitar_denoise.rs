//! Streaming spectral noise reduction for guitar before high-gain processing.
//!
//! A causal 512-point / 128-hop STFT uses square-root Hann analysis and synthesis
//! windows. A bounded Wiener-like mask attenuates noise in individual frequency
//! bins even while louder notes are present. Tonal peaks and detected attacks
//! receive protection; overlapping noise and quiet guitar cannot be perfectly
//! separated. The optional mains control is a manual fundamental notch, not a
//! detector. Harmonic notches can ring on nearby guitar notes, so are avoided.
//!
//! All buffers and FFT tables are prepared outside `process`. Knobs are saved;
//! the conservative, quiet-frame-only noise shape is deliberately transient.
use crate::effects::EffectSettings;
use std::f64::consts::TAU;

const SIZE: usize = 512;
const HOP: usize = 128;
const BINS: usize = SIZE / 2 + 1;
const OUTPUT_SIZE: usize = SIZE * 2;
const HUM_NOTCHES: usize = 1;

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

#[derive(Clone, Copy)]
struct Notch {
    b: [f64; 3],
    a: [f64; 2],
    state: [f64; 2],
}

impl Notch {
    const IDENTITY: Self = Self {
        b: [1.0, 0.0, 0.0],
        a: [0.0, 0.0],
        state: [0.0; 2],
    };

    fn new(frequency: f64, q: f64, rate: u32) -> Self {
        if frequency <= 0.0 || frequency >= rate as f64 * 0.45 {
            return Self::IDENTITY;
        }
        let (sin, cos) = (TAU * frequency / rate as f64).sin_cos();
        let alpha = sin / (2.0 * q);
        let scale = (1.0 + alpha).recip();
        Self {
            b: [scale, -2.0 * cos * scale, scale],
            a: [-2.0 * cos * scale, (1.0 - alpha) * scale],
            state: [0.0; 2],
        }
    }

    fn process(&mut self, input: f64) -> f64 {
        let output = self.b[0] * input + self.state[0];
        self.state[0] = self.b[1] * input - self.a[0] * output + self.state[1];
        self.state[1] = self.b[2] * input - self.a[1] * output;
        // Avoid denormal tails in the audio callback.
        for state in &mut self.state {
            if state.abs() < 1e-30 {
                *state = 0.0;
            }
        }
        output
    }

    fn tail_seconds(self, rate: u32) -> f64 {
        let radius = self.a[1].max(0.0).sqrt();
        if radius > 0.0 && radius < 1.0 {
            (1e-6_f64.ln() / radius.ln() / rate as f64).min(30.0)
        } else {
            0.0
        }
    }
}

struct Channel {
    input: [f64; SIZE],
    output: [f64; OUTPUT_SIZE],
    dry: [f32; SIZE],
    gain: [f64; BINS],
    power: [f64; BINS],
    noise_shape: [f64; BINS],
    previous_energy: f64,
    quiet_frames: usize,
    zero_run: usize,
    notches: [Notch; HUM_NOTCHES],
}

impl Channel {
    fn new() -> Self {
        Self {
            input: [0.0; SIZE],
            output: [0.0; OUTPUT_SIZE],
            dry: [0.0; SIZE],
            gain: [1.0; BINS],
            power: [0.0; BINS],
            noise_shape: [1.0; BINS],
            previous_energy: 0.0,
            quiet_frames: 0,
            zero_run: 0,
            notches: [Notch::IDENTITY; HUM_NOTCHES],
        }
    }

    fn clear(&mut self) {
        self.input.fill(0.0);
        self.output.fill(0.0);
        self.dry.fill(0.0);
        self.gain.fill(1.0);
        self.power.fill(0.0);
        self.noise_shape.fill(1.0);
        self.previous_energy = 0.0;
        self.quiet_frames = 0;
        self.zero_run = 0;
        for notch in &mut self.notches {
            notch.state = [0.0; 2];
        }
    }
}

pub(crate) struct GuitarDenoise {
    channels: [Channel; 2],
    fft: [Complex; SIZE],
    raw_power: [f64; BINS],
    target_gain: [f64; BINS],
    window: [f64; SIZE],
    bit_reverse: [usize; SIZE],
    twiddles: [Complex; SIZE / 2],
    input_cursor: usize,
    output_cursor: usize,
    hop_count: usize,
    sample_rate: u32,
    noise_power: f64,
    floor_rms_squared: f64,
    minimum_gain: f64,
    sensitivity: f64,
    transient_protect: f64,
    release: f64,
    quiet_required: usize,
    hum_hz: u32,
    mix: f64,
    current_mix: f64,
    mix_smoothing: f64,
}

impl GuitarDenoise {
    pub(crate) fn new(rate: u32) -> Self {
        let rate = rate.max(1);
        Self {
            channels: [Channel::new(), Channel::new()],
            fft: [Complex::default(); SIZE],
            raw_power: [0.0; BINS],
            target_gain: [1.0; BINS],
            window: std::array::from_fn(|i| {
                (0.5 - 0.5 * (TAU * i as f64 / SIZE as f64).cos()).sqrt()
            }),
            bit_reverse: std::array::from_fn(|i| i.reverse_bits() >> (usize::BITS - 9)),
            twiddles: std::array::from_fn(|i| {
                let (sin, cos) = (-TAU * i as f64 / SIZE as f64).sin_cos();
                Complex { re: cos, im: sin }
            }),
            input_cursor: 0,
            output_cursor: 0,
            hop_count: 0,
            sample_rate: rate,
            noise_power: 1e-7 * SIZE as f64 * 0.5,
            floor_rms_squared: 1e-7,
            minimum_gain: 10.0_f64.powf(-16.0 / 20.0),
            sensitivity: 1.0,
            transient_protect: 0.8,
            release: (-(HOP as f64) / (rate as f64 * 0.12)).exp(),
            quiet_required: ((rate as f64 * 0.2 / HOP as f64).ceil() as usize).max(1),
            hum_hz: 0,
            mix: 1.0,
            current_mix: 1.0,
            mix_smoothing: (-1.0 / (rate as f64 * 0.005)).exp(),
        }
    }

    pub(crate) fn update(&mut self, settings: &EffectSettings, rate: u32) {
        let EffectSettings::GuitarDenoise {
            noise_floor_db,
            reduction_db,
            sensitivity,
            transient_protect,
            release_ms,
            hum_hz,
            mix,
        } = *settings
        else {
            return;
        };
        let rate = rate.max(1);
        let mix = finite(mix, 1.0).clamp(0.0, 1.0) as f64;
        let hum_hz = match finite(hum_hz, 0.0) {
            50.0 => 50,
            60.0 => 60,
            _ => 0,
        };
        let rate_changed = rate != self.sample_rate;
        let hum_changed = hum_hz != self.hum_hz;
        let reset = rate_changed || (mix == 0.0) != (self.mix == 0.0);
        self.sample_rate = rate;
        self.mix = mix;
        self.hum_hz = hum_hz;
        self.mix_smoothing = (-1.0 / (rate as f64 * 0.005)).exp();
        self.floor_rms_squared =
            10.0_f64.powf(finite(noise_floor_db, -70.0).clamp(-100.0, -25.0) as f64 / 10.0);
        // A white-noise FFT bin has E{|X[k]|²} = RMS² * sum(window²).
        self.noise_power = self.floor_rms_squared * SIZE as f64 * 0.5;
        self.minimum_gain =
            10.0_f64.powf(-finite(reduction_db, 16.0).clamp(0.0, 30.0) as f64 / 20.0);
        self.sensitivity = finite(sensitivity, 1.0).clamp(0.5, 3.0) as f64;
        self.transient_protect = finite(transient_protect, 0.8).clamp(0.0, 1.0) as f64;
        self.release = (-(HOP as f64)
            / (rate as f64 * finite(release_ms, 120.0).clamp(20.0, 500.0) as f64 * 0.001))
            .exp();
        self.quiet_required = ((rate as f64 * 0.2 / HOP as f64).ceil() as usize).max(1);
        if rate_changed || hum_changed {
            for channel in &mut self.channels {
                // Fundamental only: a high-Q 250 Hz harmonic notch rings after
                // nearby B3 (~247 Hz) stops and creates noise before the drive.
                channel.notches = [Notch::new(hum_hz as f64, 60.0, rate)];
            }
        }
        if reset {
            self.reset();
        }
    }

    pub(crate) fn latency_frames(&self) -> usize {
        if self.mix == 0.0 { 0 } else { SIZE }
    }

    pub(crate) fn tail_seconds(&self, rate: u32) -> f64 {
        if self.mix == 0.0 {
            return 0.0;
        }
        let rate = rate.max(1);
        let hum_tail = self.channels[0]
            .notches
            .iter()
            .map(|notch| notch.tail_seconds(rate))
            .fold(0.0, f64::max);
        SIZE as f64 / rate as f64 + hum_tail
    }

    pub(crate) fn reset(&mut self) {
        for channel in &mut self.channels {
            channel.clear();
        }
        self.fft.fill(Complex::default());
        self.raw_power.fill(0.0);
        self.target_gain.fill(1.0);
        self.input_cursor = 0;
        self.output_cursor = 0;
        self.hop_count = 0;
        self.current_mix = self.mix;
    }

    pub(crate) fn process(&mut self, frames: &mut [[f32; 2]]) {
        // Dry bypass deliberately avoids sanitizing or buffering the source.
        if self.mix == 0.0 {
            return;
        }
        for frame in frames {
            self.current_mix = self.mix + self.mix_smoothing * (self.current_mix - self.mix);
            for (channel, sample) in self.channels.iter_mut().zip(frame.iter_mut()) {
                channel.zero_run = if *sample == 0.0 {
                    channel.zero_run.saturating_add(1)
                } else {
                    0
                };
                let input = finite(*sample, 0.0).clamp(-16.0, 16.0);
                let dry = channel.dry[self.input_cursor] as f64;
                channel.dry[self.input_cursor] = input;
                let mut filtered = input as f64;
                if self.hum_hz != 0 {
                    // A sustained sequence of exact PCM zeros is an explicit
                    // source mute, not a measured low-level guitar/noise floor.
                    // Drop only the notch's resonant state after one hop; queued
                    // STFT samples and genuine nonzero guitar decays still drain.
                    if channel.zero_run == HOP {
                        for notch in &mut channel.notches {
                            notch.state = [0.0; 2];
                        }
                    }
                    for notch in &mut channel.notches {
                        filtered = notch.process(filtered);
                    }
                }
                channel.input[self.input_cursor] = filtered;
                let wet = channel.output[self.output_cursor];
                channel.output[self.output_cursor] = 0.0;
                *sample = (dry + self.current_mix * (wet - dry)) as f32;
            }
            self.input_cursor = (self.input_cursor + 1) % SIZE;
            self.output_cursor = (self.output_cursor + 1) % OUTPUT_SIZE;
            self.hop_count += 1;
            if self.hop_count == HOP {
                self.hop_count = 0;
                self.process_hop();
            }
        }
    }

    fn process_hop(&mut self) {
        for channel in &mut self.channels {
            for (i, spectrum) in self.fft.iter_mut().enumerate() {
                *spectrum = Complex {
                    re: channel.input[(self.input_cursor + i) % SIZE] * self.window[i],
                    im: 0.0,
                };
            }
            fft(&mut self.fft, &self.bit_reverse, &self.twiddles, false);
            for (power, spectrum) in self.raw_power.iter_mut().zip(self.fft.iter()) {
                *power = spectrum.power();
            }
            // Parseval: real FFT interior bins occur twice. DC/Nyquist once.
            let spectral_sum = self.raw_power[0]
                + self.raw_power[BINS - 1]
                + 2.0 * self.raw_power[1..BINS - 1].iter().sum::<f64>();
            let rms_squared = spectral_sum / (SIZE * SIZE / 2) as f64;
            let ratio = rms_squared / channel.previous_energy.max(self.floor_rms_squared);
            let attack = if rms_squared > self.floor_rms_squared * 4.0 {
                ((ratio - 1.5) / 2.0).clamp(0.0, 1.0) * self.transient_protect
            } else {
                0.0
            };
            channel.previous_energy = rms_squared;

            // Only low-level, spectrally diffuse, nonzero frames can teach the
            // noise shape. A digital-zero export tail is never a noise profile.
            let sum = self.raw_power[1..BINS - 1].iter().sum::<f64>();
            let mean = sum / (BINS - 2) as f64;
            let peak = self.raw_power[1..BINS - 1]
                .iter()
                .copied()
                .fold(0.0, f64::max);
            let level_is_quiet = rms_squared > self.floor_rms_squared * 0.0025
                && rms_squared < self.floor_rms_squared * 1.6;
            let flatness = if level_is_quiet && mean > 1e-24 {
                (self.raw_power[1..BINS - 1]
                    .iter()
                    .map(|power| power.max(1e-30).ln())
                    .sum::<f64>()
                    / (BINS - 2) as f64)
                    .exp()
                    / mean
            } else {
                0.0
            };
            let quiet = level_is_quiet && flatness > 0.35 && peak < sum * 0.055;
            channel.quiet_frames = if quiet {
                channel.quiet_frames.saturating_add(1)
            } else {
                0
            };
            if channel.quiet_frames >= self.quiet_required {
                for (shape, power) in channel.noise_shape.iter_mut().zip(self.raw_power.iter()) {
                    let observed = (*power / mean.max(1e-24)).clamp(0.25, 4.0);
                    *shape += 0.02 * (observed - *shape);
                }
            }

            for i in 0..BINS {
                let neighborhood = self.raw_power[i] * 0.5
                    + self.raw_power[i.saturating_sub(1)] * 0.25
                    + self.raw_power[(i + 1).min(BINS - 1)] * 0.25;
                // Short PSD averaging limits isolated-bin musical noise.
                channel.power[i] += 0.35 * (neighborhood - channel.power[i]);
                let noise = self.noise_power * channel.noise_shape[i] * self.sensitivity;
                let power = channel.power[i].max(neighborhood * 0.65);
                let estimate = (1.0 - noise / power.max(1e-30))
                    .max(0.0)
                    .max(self.minimum_gain);
                // Strong narrow peaks belong to the guitar with high confidence.
                // This safeguard also prevents erasing a note during its decay.
                let tonal = self.raw_power[i] > noise * 25.0;
                self.target_gain[i] = if tonal { 1.0 } else { estimate.max(attack) };
            }
            for i in 0..BINS {
                let target = self.target_gain[i] * 0.6
                    + self.target_gain[i.saturating_sub(1)] * 0.2
                    + self.target_gain[(i + 1).min(BINS - 1)] * 0.2;
                let target = if self.target_gain[i] == 1.0 {
                    1.0
                } else {
                    target
                };
                let smoothing = if target > channel.gain[i] {
                    0.15 // fast reopening preserves an attack
                } else {
                    self.release // a slower fall preserves guitar decays
                };
                channel.gain[i] = target + smoothing * (channel.gain[i] - target);
                self.fft[i].re *= channel.gain[i];
                self.fft[i].im *= channel.gain[i];
                if i > 0 && i < SIZE / 2 {
                    self.fft[SIZE - i] = Complex {
                        re: self.fft[i].re,
                        im: -self.fft[i].im,
                    };
                }
            }
            fft(&mut self.fft, &self.bit_reverse, &self.twiddles, true);
            for (i, spectrum) in self.fft.iter().enumerate() {
                let position = (self.output_cursor + i) % OUTPUT_SIZE;
                // Four 75%-overlapped periodic Hann windows sum to two.
                channel.output[position] += spectrum.re * self.window[i] * 0.5;
            }
        }
    }
}

fn finite(value: f32, fallback: f32) -> f32 {
    if value.is_finite() { value } else { fallback }
}

fn fft(
    data: &mut [Complex; SIZE],
    bit_reverse: &[usize; SIZE],
    twiddles: &[Complex; SIZE / 2],
    inverse: bool,
) {
    for (i, &j) in bit_reverse.iter().enumerate() {
        if j > i {
            data.swap(i, j);
        }
    }
    let mut length = 2;
    while length <= SIZE {
        let half = length / 2;
        let stride = SIZE / length;
        for start in (0..SIZE).step_by(length) {
            for j in 0..half {
                let mut twiddle = twiddles[j * stride];
                if inverse {
                    twiddle.im = -twiddle.im;
                }
                let even = data[start + j];
                let odd = data[start + j + half];
                let re = odd.re * twiddle.re - odd.im * twiddle.im;
                let im = odd.re * twiddle.im + odd.im * twiddle.re;
                data[start + j] = Complex {
                    re: even.re + re,
                    im: even.im + im,
                };
                data[start + j + half] = Complex {
                    re: even.re - re,
                    im: even.im - im,
                };
            }
        }
        length *= 2;
    }
    if inverse {
        for value in data {
            value.re /= SIZE as f64;
            value.im /= SIZE as f64;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effects::EffectKind;

    fn settings() -> EffectSettings {
        EffectSettings::new(EffectKind::GuitarDenoise)
    }

    fn processor(settings: &EffectSettings, rate: u32) -> GuitarDenoise {
        let mut result = GuitarDenoise::new(rate);
        result.update(settings, rate);
        result
    }

    fn signal(length: usize, rate: u32) -> Vec<[f32; 2]> {
        (0..length)
            .map(|i| {
                let t = i as f64 / rate as f64;
                [
                    (0.2 * (TAU * 220.0 * t).sin() + 0.07 * (TAU * 1320.0 * t).sin()) as f32,
                    (0.13 * (TAU * 330.0 * t).sin()) as f32,
                ]
            })
            .collect()
    }

    fn rendered(settings: &EffectSettings, input: &[[f32; 2]], rate: u32) -> Vec<[f32; 2]> {
        let mut effect = processor(settings, rate);
        let latency = effect.latency_frames();
        let mut result = input.to_vec();
        result.resize(input.len() + latency, [0.0; 2]);
        for block in result.chunks_mut(137) {
            effect.process(block);
        }
        result[latency..].to_vec()
    }

    fn set_noise(settings: &mut EffectSettings, floor: f32, protect: f32) {
        let EffectSettings::GuitarDenoise {
            noise_floor_db,
            transient_protect,
            reduction_db,
            release_ms,
            ..
        } = settings
        else {
            unreachable!()
        };
        *noise_floor_db = floor;
        *transient_protect = protect;
        *reduction_db = 24.0;
        *release_ms = 40.0;
    }

    fn noise(state: &mut u32) -> f32 {
        *state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        ((*state as f64 / u32::MAX as f64) * 2.0 - 1.0) as f32
    }

    fn rms(values: impl Iterator<Item = f64>, length: usize) -> f64 {
        (values.map(|v| v * v).sum::<f64>() / length as f64).sqrt()
    }

    #[test]
    fn unity_wola_reconstructs_first_sample_and_reports_exact_latency() {
        let mut settings = settings();
        let EffectSettings::GuitarDenoise { reduction_db, .. } = &mut settings else {
            unreachable!()
        };
        *reduction_db = 0.0;
        for rate in [8_000, 44_100, 48_000, 96_000] {
            let mut effect = processor(&settings, rate);
            assert_eq!(effect.latency_frames(), SIZE);
            let mut input = signal(4_111, rate);
            input[0] = [0.9, -0.3];
            let mut output = input.clone();
            output.resize(input.len() + SIZE, [0.0; 2]);
            effect.process(&mut output);
            assert!(
                output[..SIZE]
                    .iter()
                    .flatten()
                    .all(|sample| sample.abs() < 1e-12)
            );
            for (original, result) in input.iter().zip(&output[SIZE..]) {
                for channel in 0..2 {
                    assert!((original[channel] - result[channel]).abs() < 2e-7);
                }
            }
        }
    }

    #[test]
    fn zero_mix_is_bit_exact_and_disabling_then_reenabling_has_no_stale_tail() {
        let mut settings = settings();
        let mut effect = processor(&settings, 48_000);
        effect.process(&mut signal(3_000, 48_000));
        let EffectSettings::GuitarDenoise { mix, .. } = &mut settings else {
            unreachable!()
        };
        *mix = 0.0;
        effect.update(&settings, 48_000);
        assert_eq!(effect.latency_frames(), 0);
        assert_eq!(effect.tail_seconds(48_000), 0.0);
        let mut input = vec![[-0.0, f32::NAN], [f32::INFINITY, -0.7], [0.1, 0.2]];
        let expected = input.clone();
        effect.process(&mut input);
        for (actual, expected) in input.iter().flatten().zip(expected.iter().flatten()) {
            assert_eq!(actual.to_bits(), expected.to_bits());
        }
        let EffectSettings::GuitarDenoise { mix, .. } = &mut settings else {
            unreachable!()
        };
        *mix = 1.0;
        effect.update(&settings, 48_000);
        let mut silence = vec![[0.0; 2]; SIZE * 3];
        effect.process(&mut silence);
        assert!(silence.iter().all(|frame| *frame == [0.0; 2]));
    }

    #[test]
    fn noise_is_reduced_during_a_continuously_played_chord_and_harmonics_survive() {
        let rate = 48_000;
        let length = rate as usize * 2;
        let mut settings = settings();
        set_noise(&mut settings, -45.0, 0.8);
        let mut state = 91;
        let clean: Vec<[f32; 2]> = (0..length)
            .map(|i| {
                let t = i as f64 / rate as f64;
                let value = (0.12 * (TAU * 187.5 * t).sin()
                    + 0.07 * (TAU * 281.25 * t).sin()
                    + 0.04 * (TAU * 937.5 * t).sin()
                    + 0.018 * (TAU * 2812.5 * t).sin()) as f32;
                [value, value]
            })
            .collect();
        let noisy: Vec<[f32; 2]> = clean
            .iter()
            .map(|frame| {
                [
                    frame[0] + noise(&mut state) * 0.00974,
                    frame[1] + noise(&mut state) * 0.00974,
                ]
            })
            .collect();
        let output = rendered(&settings, &noisy, rate);
        // Above 6 kHz no intentional harmonic exists. Measure FFT energy in that
        // region on the known clean-signal residual, during the sustained chord.
        let start = rate as usize / 2;
        let tables = GuitarDenoise::new(rate);
        let high_energy = |samples: &[[f32; 2]]| {
            let mut energy = 0.0;
            let mut blocks = 0;
            for offset in (start..length - SIZE).step_by(SIZE) {
                let mut spectrum = std::array::from_fn(|i| Complex {
                    re: (samples[offset + i][0] - clean[offset + i][0]) as f64,
                    im: 0.0,
                });
                fft(&mut spectrum, &tables.bit_reverse, &tables.twiddles, false);
                energy += 2.0
                    * spectrum[64..SIZE / 2]
                        .iter()
                        .map(|bin| bin.power())
                        .sum::<f64>()
                    + spectrum[SIZE / 2].power();
                blocks += 1;
            }
            (energy / (blocks * SIZE * SIZE) as f64).sqrt()
        };
        let attenuation = 20.0 * (high_energy(&output) / high_energy(&noisy)).log10();
        println!("active-chord 6–24 kHz noise attenuation: {attenuation:.2} dB");
        assert!(attenuation < -7.0, "noise attenuation {attenuation:.2} dB");
        for frequency in [187.5, 281.25, 937.5, 2812.5] {
            let amplitude = |samples: &[[f32; 2]]| {
                let (mut re, mut im) = (0.0, 0.0);
                for (i, frame) in samples.iter().enumerate().skip(start) {
                    let phase = TAU * frequency * i as f64 / rate as f64;
                    re += frame[0] as f64 * phase.cos();
                    im += frame[0] as f64 * phase.sin();
                }
                (re * re + im * im).sqrt()
            };
            let change = 20.0 * (amplitude(&output) / amplitude(&clean)).log10();
            println!("active-chord {frequency} Hz harmonic change: {change:.3} dB");
            assert!(change.abs() < 0.5, "{frequency} Hz changed {change:.2} dB");
        }
    }

    #[test]
    fn pick_attack_protection_preserves_broadband_onset_energy() {
        let rate = 48_000;
        let mut input = vec![[0.0; 2]; 24_000];
        let mut state = 12;
        for (i, frame) in input.iter_mut().enumerate() {
            let idle = noise(&mut state) * 0.00308;
            let pick = if (8_000..8_480).contains(&i) {
                noise(&mut state) * 0.045 * (-(i as f64 - 8_000.0) / 100.0).exp() as f32
            } else {
                0.0
            };
            let body = if i >= 8_000 {
                (0.08
                    * (TAU * 220.0 * (i - 8_000) as f64 / rate as f64).sin()
                    * (-(i as f64 - 8_000.0) / 8_000.0).exp()) as f32
            } else {
                0.0
            };
            *frame = [idle + pick + body; 2];
        }
        let mut protected = settings();
        set_noise(&mut protected, -50.0, 1.0);
        let mut unprotected = protected.clone();
        let EffectSettings::GuitarDenoise {
            transient_protect, ..
        } = &mut unprotected
        else {
            unreachable!()
        };
        *transient_protect = 0.0;
        let protected = rendered(&protected, &input, rate);
        let unprotected = rendered(&unprotected, &input, rate);
        let attack = |data: &[[f32; 2]]| rms((8_000..8_150).map(|i| data[i][0] as f64), 150);
        assert!(attack(&protected) >= attack(&unprotected));
        assert!(attack(&protected) / attack(&input) > 0.9);
    }

    #[test]
    fn stereo_channels_are_independent_and_blocks_and_reset_are_deterministic() {
        let settings = settings();
        let mut input = signal(8_131, 44_100);
        input.resize(input.len() + SIZE, [0.0; 2]);
        let mut whole = input.clone();
        let mut effect = processor(&settings, 44_100);
        effect.process(&mut whole);
        let mut partitioned = input.clone();
        effect.reset();
        for block in partitioned.chunks_mut(31) {
            effect.process(block);
        }
        assert_eq!(whole, partitioned);
        effect.reset();
        let mut left_only = input.clone();
        for frame in &mut left_only {
            frame[1] = 0.0;
        }
        effect.process(&mut left_only);
        for (both, left) in whole.iter().zip(left_only) {
            assert_eq!(both[0].to_bits(), left[0].to_bits());
            assert_eq!(left[1], 0.0);
        }
    }

    #[test]
    fn positive_mix_changes_are_smoothed_without_changing_latency() {
        let mut settings = settings();
        set_noise(&mut settings, -45.0, 0.0);
        let mut state = 117;
        let input: Vec<[f32; 2]> = (0..12_000)
            .map(|_| [noise(&mut state) * 0.00974; 2])
            .collect();
        let mut changing = processor(&settings, 48_000);
        let mut unchanged = processor(&settings, 48_000);
        let mut warmup = input[..10_000].to_vec();
        changing.process(&mut warmup);
        let mut warmup = input[..10_000].to_vec();
        unchanged.process(&mut warmup);
        let EffectSettings::GuitarDenoise { mix, .. } = &mut settings else {
            unreachable!()
        };
        *mix = 0.1;
        changing.update(&settings, 48_000);
        let mut transition = input[10_000..].to_vec();
        let mut wet = transition.clone();
        changing.process(&mut transition);
        unchanged.process(&mut wet);
        assert_eq!(changing.latency_frames(), SIZE);
        let dry = input[10_000 - SIZE][0];
        let instant_change = dry + 0.1 * (wet[0][0] - dry);
        assert!((transition[0][0] - wet[0][0]).abs() < (instant_change - wet[0][0]).abs() * 0.01);
        // Five milliseconds is the smoothing time constant; after 2000 frames
        // the new amount is settled while all samples retain the same delay.
        assert!((changing.current_mix - 0.1).abs() < 0.0003);
    }

    #[test]
    fn changing_manual_hum_mode_retains_queued_audio_and_noise_shape() {
        let mut settings = settings();
        let mut effect = processor(&settings, 48_000);
        let mut warmup = vec![[0.1, -0.1]; 4_000];
        effect.process(&mut warmup);
        effect.channels[0].noise_shape[20] = 1.5;
        let EffectSettings::GuitarDenoise { hum_hz, .. } = &mut settings else {
            unreachable!()
        };
        *hum_hz = 50.0;
        effect.update(&settings, 48_000);
        assert_eq!(effect.latency_frames(), SIZE);
        assert_eq!(effect.channels[0].noise_shape[20], 1.5);
        let mut continuation = vec![[0.1, -0.1]; SIZE];
        effect.process(&mut continuation);
        assert!(continuation.iter().all(|frame| frame[0].abs() > 0.08));
        assert!(continuation.iter().all(|frame| frame[1].abs() > 0.08));
    }

    #[test]
    fn tonal_notes_and_digital_zero_tails_never_teach_a_noise_shape() {
        let mut settings = settings();
        set_noise(&mut settings, -45.0, 0.8);
        let mut effect = processor(&settings, 48_000);
        let mut tone: Vec<[f32; 2]> = (0..48_000)
            .map(|i| [(0.003 * (TAU * 220.0 * i as f64 / 48_000.0).sin()) as f32; 2])
            .collect();
        effect.process(&mut tone);
        assert!(
            effect
                .channels
                .iter()
                .all(|channel| channel.noise_shape == [1.0; BINS])
        );
        let mut silence = vec![[0.0; 2]; 48_000];
        effect.process(&mut silence);
        assert!(
            effect
                .channels
                .iter()
                .all(|channel| channel.noise_shape == [1.0; BINS])
        );
    }

    #[test]
    fn manual_hum_notches_remove_mains_and_preserve_separate_guitar_tones() {
        for hum in [50.0, 60.0] {
            let mut settings = settings();
            let EffectSettings::GuitarDenoise {
                hum_hz,
                reduction_db,
                ..
            } = &mut settings
            else {
                unreachable!()
            };
            *hum_hz = hum;
            *reduction_db = 0.0;
            let input: Vec<[f32; 2]> = (0..192_000)
                .map(|i| {
                    let phase = TAU * i as f64 / 48_000.0;
                    [(0.01 * (hum as f64 * phase).sin()
                        + 0.05 * (220.0 * phase).sin()
                        + 0.02 * (1319.0 * phase).sin()) as f32; 2]
                })
                .collect();
            let output = rendered(&settings, &input, 48_000);
            for (frequency, maximum_loss) in [(hum as f64, -40.0), (220.0, -0.5), (1319.0, -0.1)] {
                let amplitude = |signal: &[[f32; 2]]| {
                    let (mut re, mut im) = (0.0, 0.0);
                    for (i, frame) in signal.iter().enumerate().skip(144_000) {
                        let phase = TAU * frequency * i as f64 / 48_000.0;
                        re += frame[0] as f64 * phase.cos();
                        im += frame[0] as f64 * phase.sin();
                    }
                    (re * re + im * im).sqrt()
                };
                let change = 20.0 * (amplitude(&output) / amplitude(&input)).log10();
                if frequency == hum as f64 {
                    assert!(change < maximum_loss, "{hum} Hz hum: {change:.2} dB");
                } else {
                    assert!(change > maximum_loss, "{frequency} Hz tone: {change:.2} dB");
                }
            }
        }
    }

    #[test]
    fn slightly_drifting_fifty_hertz_hum_does_not_erase_nearby_guitar_notes() {
        let mut settings = settings();
        let EffectSettings::GuitarDenoise {
            hum_hz,
            reduction_db,
            ..
        } = &mut settings
        else {
            unreachable!()
        };
        *hum_hz = 50.0;
        *reduction_db = 0.0;
        // Test each note separately to avoid non-integer-window cross leakage.
        for frequency in [50.052, 150.156, 250.26, 146.83, 164.81, 246.94, 329.63] {
            let input: Vec<[f32; 2]> = (0..96_000)
                .map(|i| [(0.05 * (TAU * frequency * i as f64 / 48_000.0).sin()) as f32; 2])
                .collect();
            let output = rendered(&settings, &input, 48_000);
            let input_rms = rms(input[48_000..].iter().map(|frame| frame[0] as f64), 48_000);
            let output_rms = rms(output[48_000..].iter().map(|frame| frame[0] as f64), 48_000);
            let change = 20.0 * (output_rms / input_rms).log10();
            println!("manual 50 Hz mode, {frequency} Hz component change: {change:.3} dB");
            if frequency < 51.0 {
                assert!(change < -10.0, "hum {frequency} Hz: {change:.2} dB");
            } else {
                assert!(change > -0.5, "note {frequency} Hz: {change:.2} dB");
            }
        }
    }

    #[test]
    fn stopping_a_nearby_b3_note_does_not_create_a_new_hum_tail() {
        let mut settings = settings();
        let EffectSettings::GuitarDenoise {
            hum_hz,
            reduction_db,
            ..
        } = &mut settings
        else {
            unreachable!()
        };
        *hum_hz = 50.0;
        *reduction_db = 0.0;
        let rate = 48_000;
        let stop = 12_000;
        let input: Vec<[f32; 2]> = (0..36_000)
            .map(|i| {
                if i < stop {
                    [(0.15 * (TAU * 246.94 * i as f64 / rate as f64).sin()) as f32; 2]
                } else {
                    [0.0; 2]
                }
            })
            .collect();
        let output = rendered(&settings, &input, rate);
        let tail = &output[stop + 1_920..stop + 14_400];
        let level = 20.0 * rms(tail.iter().map(|frame| frame[0] as f64), tail.len()).log10();
        // A former Q140 250 Hz harmonic notch produced -36.5 dBFS here. The
        // fundamental-only filter's quiet tail is approximately -80 dBFS.
        assert!(level < -65.0, "stopped B3 tail: {level:.2} dBFS");
    }

    #[test]
    fn an_explicit_digital_mute_clears_hum_state_after_preserving_queued_audio() {
        let mut settings = settings();
        let EffectSettings::GuitarDenoise { hum_hz, .. } = &mut settings else {
            unreachable!()
        };
        *hum_hz = 50.0;
        let rate = 48_000;
        let stop = 24_000;
        let input: Vec<[f32; 2]> = (0..48_000)
            .map(|i| {
                if i < stop {
                    let phase = TAU * i as f64 / rate as f64;
                    [
                        (0.1 * (220.0 * phase).sin() + 0.01 * (50.052 * phase).sin()) as f32,
                        (0.07 * (329.63 * phase).sin() + 0.009 * (50.052 * phase).sin()) as f32,
                    ]
                } else {
                    [0.0; 2]
                }
            })
            .collect();
        let output = rendered(&settings, &input, rate);
        // The buffered last note is still audible immediately before the mute.
        let preceding = &output[stop - HOP..stop];
        assert!(rms(preceding.iter().map(|frame| frame[0] as f64), HOP) > 0.05);
        assert!(
            output[stop + SIZE + HOP..]
                .iter()
                .flatten()
                .all(|sample| sample.abs() < 1e-7)
        );
        // Normal low-level decays are never classified as an explicit mute.
        let mut effect = processor(&settings, rate);
        let mut quiet = vec![[1e-9, -1e-9]; SIZE * 2];
        effect.process(&mut quiet);
        assert!(effect.channels.iter().all(|channel| channel.zero_run == 0));
        effect.reset();
        assert!(effect.channels.iter().all(|channel| channel.zero_run == 0));
    }

    #[test]
    fn all_knob_extremes_nonfinite_input_and_low_rates_remain_finite() {
        for rate in [1, 8_000, 11_025, 44_100, 96_000, 384_000] {
            for extremes in [false, true] {
                let settings = EffectSettings::GuitarDenoise {
                    noise_floor_db: if extremes { -25.0 } else { f32::NAN },
                    reduction_db: if extremes { 30.0 } else { f32::INFINITY },
                    sensitivity: if extremes { 3.0 } else { f32::NAN },
                    transient_protect: if extremes { 1.0 } else { f32::NAN },
                    release_ms: if extremes { 20.0 } else { f32::NEG_INFINITY },
                    hum_hz: if extremes { 60.0 } else { f32::NAN },
                    mix: if extremes { 0.25 } else { f32::NAN },
                };
                let mut effect = processor(&settings, rate);
                let mut input = signal(4_101, rate);
                input[0] = [f32::NAN, f32::INFINITY];
                input[1] = [f32::MAX, f32::MIN];
                effect.process(&mut input);
                assert!(input.iter().flatten().all(|value| value.is_finite()));
                assert!(effect.tail_seconds(rate).is_finite());
            }
        }
    }

    #[test]
    fn partial_mix_has_aligned_dry_path_and_reported_tail_flushes_impulse() {
        let mut settings = settings();
        let EffectSettings::GuitarDenoise {
            reduction_db,
            mix,
            hum_hz,
            ..
        } = &mut settings
        else {
            unreachable!()
        };
        *reduction_db = 0.0;
        *mix = 0.37;
        *hum_hz = 50.0;
        let mut effect = processor(&settings, 48_000);
        let tail = (effect.tail_seconds(48_000) * 48_000.0).ceil() as usize;
        let mut impulse = vec![[0.0; 2]; tail + SIZE * 2];
        impulse[0] = [1.0, -1.0];
        effect.process(&mut impulse);
        assert!(
            impulse[..SIZE]
                .iter()
                .flatten()
                .all(|sample| sample.abs() < 1e-12)
        );
        assert!(impulse[SIZE][0] > 0.95);
        assert!(
            impulse[tail..]
                .iter()
                .flatten()
                .all(|sample| sample.abs() < 1e-5)
        );
    }
}
