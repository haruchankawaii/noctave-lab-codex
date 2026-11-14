//! Transparent guitar preparation for a following drive or amp effect.
//!
//! Four minimum-phase RBJ filters control rumble, body and definition. This
//! processor does not synthesize a pickup model or restore missing harmonics.
//! Coefficients are prepared during `update`; the audio path allocates nothing.
use crate::effects::EffectSettings;
use std::f64::consts::{FRAC_1_SQRT_2, TAU};

#[derive(Clone, Copy)]
struct Coefficients {
    b: [f64; 3],
    a: [f64; 2],
}

impl Coefficients {
    const IDENTITY: Self = Self {
        b: [1.0, 0.0, 0.0],
        a: [0.0, 0.0],
    };

    fn normalized(b: [f64; 3], a: [f64; 3]) -> Self {
        Self {
            b: b.map(|value| value / a[0]),
            a: [a[1] / a[0], a[2] / a[0]],
        }
    }

    fn high_pass(frequency: f64, rate: u32) -> Self {
        let (sin, cos) = omega(frequency, rate).sin_cos();
        let alpha = sin / (2.0 * FRAC_1_SQRT_2);
        Self::normalized(
            [(1.0 + cos) * 0.5, -(1.0 + cos), (1.0 + cos) * 0.5],
            [1.0 + alpha, -2.0 * cos, 1.0 - alpha],
        )
    }

    fn bell(frequency: f64, gain_db: f64, q: f64, rate: u32) -> Self {
        if gain_db == 0.0 {
            return Self::IDENTITY;
        }
        let (sin, cos) = omega(frequency, rate).sin_cos();
        let alpha = sin / (2.0 * q);
        let gain = 10.0_f64.powf(gain_db / 40.0);
        Self::normalized(
            [1.0 + alpha * gain, -2.0 * cos, 1.0 - alpha * gain],
            [1.0 + alpha / gain, -2.0 * cos, 1.0 - alpha / gain],
        )
    }

    fn high_shelf(frequency: f64, gain_db: f64, rate: u32) -> Self {
        if gain_db == 0.0 {
            return Self::IDENTITY;
        }
        let (sin, cos) = omega(frequency, rate).sin_cos();
        let gain = 10.0_f64.powf(gain_db / 40.0);
        let shelf = gain.sqrt() * sin / FRAC_1_SQRT_2;
        Self::normalized(
            [
                gain * ((gain + 1.0) + (gain - 1.0) * cos + shelf),
                -2.0 * gain * ((gain - 1.0) + (gain + 1.0) * cos),
                gain * ((gain + 1.0) + (gain - 1.0) * cos - shelf),
            ],
            [
                (gain + 1.0) - (gain - 1.0) * cos + shelf,
                2.0 * ((gain - 1.0) - (gain + 1.0) * cos),
                (gain + 1.0) - (gain - 1.0) * cos - shelf,
            ],
        )
    }

    fn response(self, frequency: f64, rate: u32) -> [f64; 2] {
        let (sin, cos) = (TAU * frequency / rate as f64).sin_cos();
        let (sin2, cos2) = (TAU * frequency * 2.0 / rate as f64).sin_cos();
        let nr = self.b[0] + self.b[1] * cos + self.b[2] * cos2;
        let ni = -self.b[1] * sin - self.b[2] * sin2;
        let dr = 1.0 + self.a[0] * cos + self.a[1] * cos2;
        let di = -self.a[0] * sin - self.a[1] * sin2;
        let denominator = (dr * dr + di * di).max(1e-30);
        [
            (nr * dr + ni * di) / denominator,
            (ni * dr - nr * di) / denominator,
        ]
    }

    fn tail_seconds(self, rate: u32) -> f64 {
        let discriminant = self.a[0] * self.a[0] - 4.0 * self.a[1];
        let radius = if discriminant < 0.0 {
            self.a[1].max(0.0).sqrt()
        } else {
            let root = discriminant.sqrt();
            ((-self.a[0] + root) * 0.5)
                .abs()
                .max(((-self.a[0] - root) * 0.5).abs())
        };
        if radius > 0.0 && radius < 1.0 {
            (1e-4_f64.ln() / radius.ln() / rate as f64).min(30.0)
        } else {
            0.0
        }
    }
}

fn omega(frequency: f64, rate: u32) -> f64 {
    TAU * frequency.min(rate as f64 * 0.49) / rate as f64
}

fn bounded(value: f32, min: f32, max: f32, fallback: f32) -> f64 {
    if value.is_finite() {
        value.clamp(min, max) as f64
    } else {
        fallback as f64
    }
}

struct Prepared {
    coefficients: [Coefficients; 4],
    trim: f64,
    mix: f64,
}

impl Prepared {
    fn from_settings(settings: &EffectSettings, rate: u32) -> Option<Self> {
        let EffectSettings::GuitarFocus {
            low_cut_hz,
            body_hz,
            body_db,
            definition,
            input_trim_db,
            mix,
        } = settings
        else {
            return None;
        };
        let low_cut = bounded(*low_cut_hz, 30.0, 200.0, 75.0);
        let body = bounded(*body_hz, 150.0, 700.0, 320.0);
        let body_gain = bounded(*body_db, -9.0, 3.0, -4.0);
        let definition = bounded(*definition, 0.0, 1.0, 0.45);
        let trim_db = bounded(*input_trim_db, -18.0, 6.0, -6.0);
        Some(Self {
            coefficients: [
                Coefficients::high_pass(low_cut, rate),
                Coefficients::bell(body, body_gain, 0.85, rate),
                Coefficients::bell(1800.0, definition * 6.0, 0.72, rate),
                Coefficients::high_shelf(3500.0, definition * 2.0, rate),
            ],
            trim: 10.0_f64.powf(trim_db / 20.0),
            mix: bounded(*mix, 0.0, 1.0, 1.0),
        })
    }
}

/// Target filter response, including Input Trim and the phase of parallel Mix.
/// This uses the coefficients heard in playback; it is not a live spectrum.
pub fn response_db(settings: &EffectSettings, frequency_hz: f32, sample_rate: u32) -> f32 {
    let rate = sample_rate.clamp(1, 384_000);
    let Some(prepared) = Prepared::from_settings(settings, rate) else {
        return 0.0;
    };
    if prepared.mix == 0.0 {
        return 0.0;
    }
    let frequency = if frequency_hz.is_finite() {
        (frequency_hz as f64).clamp(0.0, rate as f64 * 0.4999)
    } else {
        1000.0_f64.min(rate as f64 * 0.4999)
    };
    let mut response = [prepared.trim, 0.0];
    for coefficient in prepared.coefficients {
        let next = coefficient.response(frequency, rate);
        response = [
            response[0] * next[0] - response[1] * next[1],
            response[0] * next[1] + response[1] * next[0],
        ];
    }
    let real = 1.0 - prepared.mix + prepared.mix * response[0];
    let imaginary = prepared.mix * response[1];
    (10.0 * (real * real + imaginary * imaginary).max(1e-30).log10()).clamp(-300.0, 300.0) as f32
}

struct Smooth {
    current: f64,
    target: f64,
    coefficient: f64,
    initialized: bool,
}

impl Smooth {
    fn new(rate: u32) -> Self {
        Self {
            current: 0.0,
            target: 0.0,
            coefficient: (-1.0 / (rate as f64 * 0.005)).exp(),
            initialized: false,
        }
    }

    fn set(&mut self, value: f64, rate: u32) {
        self.target = value;
        self.coefficient = (-1.0 / (rate as f64 * 0.005)).exp();
        if !self.initialized {
            self.current = value;
            self.initialized = true;
        }
    }

    fn next(&mut self) -> f64 {
        if (self.current - self.target).abs() < 1e-7 {
            self.current = self.target;
        } else {
            self.current = self.target + self.coefficient * (self.current - self.target);
        }
        self.current
    }

    fn reset(&mut self) {
        self.current = self.target;
    }
}

struct Filter {
    coefficients: Coefficients,
    state: [[f64; 2]; 2],
}

impl Filter {
    fn new() -> Self {
        Self {
            coefficients: Coefficients::IDENTITY,
            state: [[0.0; 2]; 2],
        }
    }

    fn process(&mut self, sample: f64, channel: usize) -> f64 {
        let coefficients = self.coefficients;
        let state = &mut self.state[channel];
        let output = coefficients.b[0] * sample + state[0];
        state[0] = coefficients.b[1] * sample - coefficients.a[0] * output + state[1];
        state[1] = coefficients.b[2] * sample - coefficients.a[1] * output;
        for value in state {
            if !value.is_finite() || value.abs() < 1e-24 {
                *value = 0.0;
            }
        }
        if output.is_finite() { output } else { 0.0 }
    }
}

/// Allocation-free stereo EQ/gain. Each channel has independent filter history.
pub(crate) struct GuitarFocus {
    filters: [Filter; 4],
    trim: Smooth,
    mix: Smooth,
}

impl GuitarFocus {
    pub(crate) fn new(sample_rate: u32) -> Self {
        let rate = sample_rate.clamp(1, 384_000);
        Self {
            filters: std::array::from_fn(|_| Filter::new()),
            trim: Smooth::new(rate),
            mix: Smooth::new(rate),
        }
    }

    pub(crate) fn update(&mut self, settings: &EffectSettings, sample_rate: u32) {
        let rate = sample_rate.clamp(1, 384_000);
        let Some(prepared) = Prepared::from_settings(settings, rate) else {
            return;
        };
        for (filter, coefficient) in self.filters.iter_mut().zip(prepared.coefficients) {
            filter.coefficients = coefficient;
        }
        self.trim.set(prepared.trim, rate);
        self.mix.set(prepared.mix, rate);
    }

    pub(crate) fn process(&mut self, frames: &mut [[f32; 2]]) {
        if self.mix.current == 0.0 && self.mix.target == 0.0 {
            return;
        }
        for frame in frames {
            let trim = self.trim.next();
            let mix = self.mix.next();
            for (channel, sample) in frame.iter_mut().enumerate() {
                let dry = if sample.is_finite() {
                    *sample as f64
                } else {
                    0.0
                };
                let mut wet = dry;
                for filter in &mut self.filters {
                    wet = filter.process(wet, channel);
                }
                if mix > 0.0 {
                    let output = dry * (1.0 - mix) + wet * trim * mix;
                    let output = output as f32;
                    *sample = if output.is_finite() { output } else { 0.0 };
                }
            }
        }
    }

    pub(crate) fn reset(&mut self) {
        for filter in &mut self.filters {
            filter.state = [[0.0; 2]; 2];
        }
        self.trim.reset();
        self.mix.reset();
    }

    pub(crate) fn tail_seconds(&self, sample_rate: u32) -> f64 {
        if self.mix.current == 0.0 && self.mix.target == 0.0 {
            return 0.0;
        }
        let rate = sample_rate.clamp(1, 384_000);
        self.filters
            .iter()
            .map(|filter| filter.coefficients.tail_seconds(rate))
            .sum::<f64>()
    }
}

#[cfg(test)]
mod tests {
    use super::{GuitarFocus, response_db};
    use crate::effects::{EffectKind, EffectSettings};
    use std::f64::consts::TAU;

    const RATE: u32 = 48_000;

    fn defaults() -> EffectSettings {
        EffectSettings::new(EffectKind::GuitarFocus)
    }

    fn processor(settings: &EffectSettings, rate: u32) -> GuitarFocus {
        let mut processor = GuitarFocus::new(rate);
        processor.update(settings, rate);
        processor
    }

    fn test_signal(frames: usize) -> Vec<[f32; 2]> {
        (0..frames)
            .map(|index| {
                let time = index as f64 / RATE as f64;
                [
                    (0.2 * (TAU * 320.0 * time).sin() + 0.055 * (TAU * 1800.0 * time).sin()) as f32,
                    (0.08 * (TAU * 130.0 * time).sin() - 0.025 * (TAU * 4600.0 * time).sin())
                        as f32,
                ]
            })
            .collect()
    }

    fn amplitude(frames: &[[f32; 2]], frequency: f64) -> f64 {
        let slice = &frames[frames.len() / 2..];
        let mut sine = 0.0;
        let mut cosine = 0.0;
        for (index, frame) in slice.iter().enumerate() {
            let phase = TAU * frequency * index as f64 / RATE as f64;
            sine += frame[0] as f64 * phase.sin();
            cosine += frame[0] as f64 * phase.cos();
        }
        2.0 * sine.hypot(cosine) / slice.len() as f64
    }

    #[test]
    fn zero_mix_preserves_every_input_bit_and_has_no_tail() {
        let mut settings = defaults();
        let EffectSettings::GuitarFocus { mix, .. } = &mut settings else {
            unreachable!()
        };
        *mix = 0.0;
        let mut input = test_signal(1024);
        input[0] = [-0.0, f32::from_bits(1)];
        let original = input.clone();
        let mut focus = processor(&settings, RATE);
        focus.process(&mut input);
        for (actual, expected) in input.iter().flatten().zip(original.iter().flatten()) {
            assert_eq!(actual.to_bits(), expected.to_bits());
        }
        assert_eq!(focus.tail_seconds(RATE), 0.0);
        assert_eq!(response_db(&settings, 320.0, RATE), 0.0);
    }

    #[test]
    fn preparation_reduces_body_and_peak_level_without_losing_definition() {
        let source = test_signal(RATE as usize);
        let mut processed = source.clone();
        processor(&defaults(), RATE).process(&mut processed);
        let body_gain = amplitude(&processed, 320.0) / amplitude(&source, 320.0);
        let definition_gain = amplitude(&processed, 1800.0) / amplitude(&source, 1800.0);
        assert!(body_gain < 0.36, "body gain={body_gain}");
        assert!(definition_gain > 0.62, "definition gain={definition_gain}");
        assert!(definition_gain / body_gain > 1.9);
        let peak = |frames: &[[f32; 2]]| {
            frames
                .iter()
                .flatten()
                .fold(0.0_f32, |peak, sample| peak.max(sample.abs()))
        };
        assert!(peak(&processed) < peak(&source) * 0.6);
    }

    #[test]
    fn response_graph_matches_audible_gain_including_partial_mix_phase() {
        for mix in [0.25, 0.7, 1.0] {
            let mut settings = defaults();
            let EffectSettings::GuitarFocus { mix: value, .. } = &mut settings else {
                unreachable!()
            };
            *value = mix;
            for frequency in [40.0, 75.0, 320.0, 1800.0, 6000.0] {
                let mut source: Vec<_> = (0..RATE)
                    .map(|index| {
                        [(0.1 * (TAU * frequency * index as f64 / RATE as f64).sin()) as f32; 2]
                    })
                    .collect();
                processor(&settings, RATE).process(&mut source);
                let measured = 20.0 * (amplitude(&source, frequency) / 0.1).log10();
                let predicted = response_db(&settings, frequency as f32, RATE) as f64;
                assert!(
                    (measured - predicted).abs() < 0.015,
                    "mix={mix}, frequency={frequency}, measured={measured}, predicted={predicted}"
                );
            }
        }
    }

    #[test]
    fn channel_state_is_independent_and_reset_removes_the_tail() {
        let mut frames: Vec<_> = test_signal(2048)
            .into_iter()
            .map(|frame| [frame[0], 0.0])
            .collect();
        let mut focus = processor(&defaults(), RATE);
        focus.process(&mut frames);
        assert!(frames.iter().all(|frame| frame[1] == 0.0));
        focus.reset();
        let mut silence = [[0.0; 2]; 2048];
        focus.process(&mut silence);
        assert!(silence.iter().flatten().all(|sample| *sample == 0.0));
    }

    #[test]
    fn reported_tail_covers_audible_filter_decay_at_slowest_cutoff() {
        let settings = EffectSettings::GuitarFocus {
            low_cut_hz: 30.0,
            body_hz: 150.0,
            body_db: 3.0,
            definition: 1.0,
            input_trim_db: 6.0,
            mix: 1.0,
        };
        for rate in [8_000, 48_000, 96_000] {
            let mut focus = processor(&settings, rate);
            let frames = (focus.tail_seconds(rate) * rate as f64).ceil() as usize + 1024;
            let mut impulse = vec![[0.0; 2]; frames];
            impulse[0][0] = 1.0;
            focus.process(&mut impulse);
            let peak = impulse
                .iter()
                .fold(0.0_f32, |peak, frame| peak.max(frame[0].abs()));
            let remaining = impulse[frames - 512..]
                .iter()
                .fold(0.0_f32, |peak, frame| peak.max(frame[0].abs()));
            assert!(
                remaining < peak * 1e-5,
                "rate={rate}, remaining={remaining}, peak={peak}"
            );
        }
    }

    #[test]
    fn block_partition_and_gain_updates_produce_identical_samples() {
        let settings = defaults();
        let mut whole = processor(&settings, RATE);
        let mut partitioned = processor(&settings, RATE);
        let mut first = test_signal(2048);
        let mut second = first.clone();
        whole.process(&mut first);
        for block in second.chunks_mut(37) {
            partitioned.process(block);
        }
        assert_eq!(first, second);
        let mut changed = settings;
        let EffectSettings::GuitarFocus {
            mix, input_trim_db, ..
        } = &mut changed
        else {
            unreachable!()
        };
        *mix = 0.3;
        *input_trim_db = -2.0;
        whole.update(&changed, RATE);
        partitioned.update(&changed, RATE);
        let mut first = test_signal(4096);
        let mut second = first.clone();
        whole.process(&mut first);
        for block in second.chunks_mut(113) {
            partitioned.process(block);
        }
        assert_eq!(first, second);
    }

    #[test]
    fn changing_mix_to_zero_ramps_then_returns_to_exact_dry_bits() {
        let mut focus = processor(&defaults(), RATE);
        focus.process(&mut test_signal(2048));
        let mut settings = defaults();
        let EffectSettings::GuitarFocus { mix, .. } = &mut settings else {
            unreachable!()
        };
        *mix = 0.0;
        focus.update(&settings, RATE);
        let source = test_signal(12_000);
        let mut processed = source.clone();
        focus.process(&mut processed);
        assert!(
            processed[..100]
                .iter()
                .zip(&source[..100])
                .any(|(a, b)| a != b)
        );
        for (actual, expected) in processed[10_000..]
            .iter()
            .flatten()
            .zip(source[10_000..].iter().flatten())
        {
            assert_eq!(actual.to_bits(), expected.to_bits());
        }
        assert_eq!(focus.tail_seconds(RATE), 0.0);
    }

    #[test]
    fn extreme_settings_invalid_numbers_and_low_rates_stay_finite() {
        for settings in [
            EffectSettings::GuitarFocus {
                low_cut_hz: 200.0,
                body_hz: 700.0,
                body_db: 3.0,
                definition: 1.0,
                input_trim_db: 6.0,
                mix: 1.0,
            },
            EffectSettings::GuitarFocus {
                low_cut_hz: 30.0,
                body_hz: 150.0,
                body_db: -9.0,
                definition: 0.0,
                input_trim_db: -18.0,
                mix: 0.6,
            },
            EffectSettings::GuitarFocus {
                low_cut_hz: f32::NAN,
                body_hz: f32::INFINITY,
                body_db: f32::NAN,
                definition: f32::NAN,
                input_trim_db: f32::NEG_INFINITY,
                mix: f32::NAN,
            },
        ] {
            for rate in [1, 8_000, 11_025, 44_100, 48_000, 96_000, 384_000] {
                let mut focus = processor(&settings, rate);
                let mut signal = test_signal(4096);
                signal[0] = [f32::NAN, f32::INFINITY];
                focus.process(&mut signal);
                assert!(signal.iter().flatten().all(|sample| sample.is_finite()));
                assert!(focus.tail_seconds(rate).is_finite());
                for frequency in [0.0, 30.0, 320.0, 1800.0, 20_000.0, f32::NAN] {
                    assert!(response_db(&settings, frequency, rate).is_finite());
                }
            }
        }
    }

    #[test]
    fn saved_focus_settings_validate_and_round_trip_without_changing_legacy_drive() {
        let settings = defaults();
        assert!(settings.validate().is_ok());
        let saved = serde_json::to_string(&settings).unwrap();
        let restored: EffectSettings = serde_json::from_str(&saved).unwrap();
        assert_eq!(restored, settings);
        let legacy = r#"{"type":"Distortion","drive_db":28.0,"tightness":0.65,"tone_hz":6500.0,"presence":0.35,"gate_db":-60.0,"output_db":-6.0,"mix":1.0}"#;
        let restored: EffectSettings = serde_json::from_str(legacy).unwrap();
        assert_eq!(restored, EffectSettings::new(EffectKind::Distortion));
        for bad in [-1.0, f32::NAN, f32::INFINITY] {
            let mut settings = defaults();
            let EffectSettings::GuitarFocus { definition, .. } = &mut settings else {
                unreachable!()
            };
            *definition = bad;
            assert!(settings.validate().is_err());
        }
    }
}
