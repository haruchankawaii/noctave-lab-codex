//! Streaming monophonic instrument tuning, separate from the audio signal path.
//!
//! The worker-side estimator uses the squared difference and cumulative mean
//! normalization described by de Cheveigne and Kawahara (YIN, JASA 2002,
//! doi:10.1121/1.1458024), with fractional lag refinement and a conservative
//! fundamental choice across harmonic candidates. This is an original, limited
//! implementation: periodicity confidence is not a probability of correctness,
//! and chords or a pure electrical hum cannot always be distinguished from a note.
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

const ANALYSIS_RATE: f64 = 12_000.0;
const WINDOW: usize = 1536;
const HOP: usize = 192;
const MIN_HZ: f64 = 35.0;
const MAX_HZ: f64 = 1400.0;
const MAX_LAG: usize = 344;
const SILENCE_DBFS: f32 = -65.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TunerSource {
    #[default]
    Input1,
    Input2,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TunerSettings {
    pub enabled: bool,
    pub source: TunerSource,
    pub reference_hz: f64,
}

impl Default for TunerSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            source: TunerSource::Input1,
            reference_hz: 440.0,
        }
    }
}

impl TunerSettings {
    /// Reject non-finite calibration rather than propagating it into UI math.
    pub fn sanitized(self) -> Self {
        Self {
            reference_hz: if self.reference_hz.is_finite() {
                self.reference_hz.clamp(400.0, 480.0)
            } else {
                440.0
            },
            ..self
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TunerState {
    #[default]
    Silence,
    Listening,
    Tracking,
    Unstable,
    /// The audio bridge uses this when the selected input is unavailable/stale.
    NoInput,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TunerReading {
    pub state: TunerState,
    /// Zero unless Tracking, so an invalid input never leaves a stale note.
    pub frequency_hz: f64,
    pub midi_note: i32,
    pub cents: f64,
    /// Periodicity confidence, not a calibrated probability of note accuracy.
    pub confidence: f32,
    pub level_dbfs: f32,
}

impl TunerReading {
    pub fn empty(state: TunerState) -> Self {
        Self {
            state,
            frequency_hz: 0.0,
            midi_note: 0,
            cents: 0.0,
            confidence: 0.0,
            level_dbfs: -100.0,
        }
    }
}

impl Default for TunerReading {
    fn default() -> Self {
        Self::empty(TunerState::Silence)
    }
}

/// Return the nearest equal-tempered MIDI note and its signed cent deviation.
/// Calibration affects the note target, never the measured physical frequency.
pub fn frequency_to_note(frequency_hz: f64, reference_hz: f64) -> Option<(i32, f64)> {
    if !frequency_hz.is_finite()
        || !reference_hz.is_finite()
        || frequency_hz <= 0.0
        || !(400.0..=480.0).contains(&reference_hz)
    {
        return None;
    }
    let midi = 69.0 + 12.0 * (frequency_hz / reference_hz).log2();
    if !(-128.0..=255.0).contains(&midi) {
        return None;
    }
    let nearest = midi.round() as i32;
    Some((nearest, (midi - nearest as f64) * 100.0))
}

pub fn note_name(midi_note: i32) -> String {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    format!(
        "{}{}",
        NAMES[midi_note.rem_euclid(12) as usize],
        midi_note.div_euclid(12) - 1
    )
}

#[derive(Clone, Copy)]
struct LowPass {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl LowPass {
    fn new(sample_rate: f64, q: f64) -> Self {
        let omega = 2.0 * PI * 2200.0_f64.min(sample_rate * 0.22) / sample_rate;
        let alpha = omega.sin() / (2.0 * q);
        let norm = 1.0 / (1.0 + alpha);
        Self {
            b0: (1.0 - omega.cos()) * 0.5 * norm,
            b1: (1.0 - omega.cos()) * norm,
            b2: (1.0 - omega.cos()) * 0.5 * norm,
            a1: -2.0 * omega.cos() * norm,
            a2: (1.0 - alpha) * norm,
            z1: 0.0,
            z2: 0.0,
        }
    }

    fn process(&mut self, input: f64) -> f64 {
        let output = self.b0 * input + self.z1;
        self.z1 = self.b1 * input - self.a1 * output + self.z2;
        self.z2 = self.b2 * input - self.a2 * output;
        output
    }
}

/// Difference at a genuinely fractional period. Comparing only integer lags
/// favors a long multiple of the period whenever it happens to land closer to
/// an integer sample. Eight-point Lagrange interpolation resolves that sampling
/// bias without interpreting FFT bins as measured pitches.
fn fractional_difference(signal: &[f64; WINDOW], lag: f64, count: usize) -> f64 {
    let integer = lag.floor() as usize;
    let fraction = lag - integer as f64;
    let mut coefficients = [1.0_f64; 8];
    for (index, coefficient) in coefficients.iter_mut().enumerate() {
        let point = index as f64 - 3.0;
        for other in 0..8 {
            if other != index {
                let other_point = other as f64 - 3.0;
                *coefficient *= (fraction - other_point) / (point - other_point);
            }
        }
    }
    let mut sum = 0.0;
    for index in 3..count - 4 {
        let shifted = index + integer - 3;
        let interpolated = coefficients
            .iter()
            .enumerate()
            .map(|(tap, &weight)| weight * signal[shifted + tap])
            .sum::<f64>();
        let delta = signal[index] - interpolated;
        sum += delta * delta;
    }
    sum
}

/// Streaming detector. Construct/configure/process on the analysis worker;
/// never call the quadratic lag analysis from a realtime audio callback.
pub struct TunerDetector {
    sample_rate: u32,
    settings: TunerSettings,
    filters: [LowPass; 2],
    dc_previous_input: f64,
    dc_previous_output: f64,
    dc_coefficient: f64,
    previous_filtered: f64,
    input_position: u64,
    next_analysis_position: f64,
    input_step: f64,
    buffer: [f64; WINDOW],
    scratch: [f64; WINDOW],
    difference: [f64; MAX_LAG + 2],
    normalized: [f64; MAX_LAG + 2],
    write: usize,
    filled: usize,
    since_analysis: usize,
    recent_power: f64,
    recent_count: usize,
    recent_level: f32,
    pitches: [f64; 3],
    pitch_count: usize,
    smoothed_log_frequency: f64,
    reading: TunerReading,
}

impl TunerDetector {
    pub fn new(sample_rate: u32) -> Self {
        // Actual capture rates are passed by the engine. A finite fallback only
        // protects callers with invalid metadata; no device rate is guessed.
        let sample_rate = sample_rate.clamp(8_000, 384_000);
        let rate = sample_rate as f64;
        Self {
            sample_rate,
            settings: TunerSettings::default(),
            filters: [LowPass::new(rate, 0.5411961), LowPass::new(rate, 1.306563)],
            dc_previous_input: 0.0,
            dc_previous_output: 0.0,
            dc_coefficient: (-2.0 * PI * 10.0 / rate).exp(),
            previous_filtered: 0.0,
            input_position: 0,
            next_analysis_position: 0.0,
            input_step: rate / ANALYSIS_RATE,
            buffer: [0.0; WINDOW],
            scratch: [0.0; WINDOW],
            difference: [0.0; MAX_LAG + 2],
            normalized: [0.0; MAX_LAG + 2],
            write: 0,
            filled: 0,
            since_analysis: 0,
            recent_power: 0.0,
            recent_count: 0,
            recent_level: -100.0,
            pitches: [0.0; 3],
            pitch_count: 0,
            smoothed_log_frequency: 0.0,
            reading: TunerReading::default(),
        }
    }

    pub fn configure(&mut self, settings: TunerSettings) {
        let settings = settings.sanitized();
        if settings != self.settings {
            self.settings = settings;
            self.reset();
        }
    }

    pub fn reset(&mut self) {
        let settings = self.settings;
        *self = Self::new(self.sample_rate);
        self.settings = settings;
        self.reading.state = if settings.enabled {
            TunerState::Listening
        } else {
            TunerState::Silence
        };
    }

    pub fn latest(&self) -> TunerReading {
        self.reading
    }

    /// Analyze selected mono samples. Chunk boundaries have no bearing on the
    /// estimate: resampling, windows and hops follow the continuous input clock.
    pub fn process(&mut self, samples: &[f32]) -> TunerReading {
        if !self.settings.enabled {
            return self.reading;
        }
        for &sample in samples {
            if !sample.is_finite() {
                self.reset();
                self.reading = TunerReading::empty(TunerState::Unstable);
                continue;
            }
            let input = sample as f64;
            let dc = input - self.dc_previous_input + self.dc_coefficient * self.dc_previous_output;
            self.dc_previous_input = input;
            self.dc_previous_output = dc;
            let first_stage = self.filters[0].process(dc);
            let filtered = self.filters[1].process(first_stage);
            let position = self.input_position as f64;
            while self.next_analysis_position <= position {
                let fraction = (self.next_analysis_position - (position - 1.0)).clamp(0.0, 1.0);
                let interpolated =
                    self.previous_filtered + fraction * (filtered - self.previous_filtered);
                self.push_analysis_sample(interpolated);
                self.next_analysis_position += self.input_step;
            }
            self.previous_filtered = filtered;
            self.input_position += 1;
        }
        self.reading
    }

    fn push_analysis_sample(&mut self, sample: f64) {
        self.buffer[self.write] = sample;
        self.write = (self.write + 1) % WINDOW;
        self.filled = (self.filled + 1).min(WINDOW);
        self.recent_power += sample * sample;
        self.recent_count += 1;
        self.since_analysis += 1;
        if self.recent_count == HOP {
            self.recent_level = (10.0 * (self.recent_power / HOP as f64).max(1e-10).log10()) as f32;
            self.recent_power = 0.0;
            self.recent_count = 0;
            if self.recent_level < SILENCE_DBFS {
                self.pitch_count = 0;
                self.reading = TunerReading::empty(TunerState::Silence);
                self.reading.level_dbfs = self.recent_level;
            }
        }
        if self.filled == WINDOW && self.since_analysis >= HOP {
            self.since_analysis = 0;
            self.analyze();
        }
    }

    fn analyze(&mut self) {
        if self.recent_level < SILENCE_DBFS {
            return;
        }
        for (index, sample) in self.scratch.iter_mut().enumerate() {
            *sample = self.buffer[(self.write + index) % WINDOW];
        }
        let minimum_lag = (ANALYSIS_RATE / MAX_HZ).floor() as usize;
        let maximum_lag = (ANALYSIS_RATE / MIN_HZ).ceil() as usize;
        let count = WINDOW - maximum_lag - 1;
        self.difference[0] = 0.0;
        self.normalized[0] = 1.0;
        let mut cumulative = 0.0;
        for lag in 1..=maximum_lag + 1 {
            let mut sum = 0.0;
            for index in 0..count {
                let delta = self.scratch[index] - self.scratch[index + lag];
                sum += delta * delta;
            }
            self.difference[lag] = sum;
            cumulative += sum;
            self.normalized[lag] = if cumulative > 1e-20 {
                sum * lag as f64 / cumulative
            } else {
                1.0
            };
        }
        let mut scores = [f64::INFINITY; MAX_LAG + 2];
        let mut offsets = [0.0; MAX_LAG + 2];
        for lag in minimum_lag..=maximum_lag {
            if self.normalized[lag] >= self.normalized[lag - 1]
                || self.normalized[lag] > self.normalized[lag + 1]
            {
                continue;
            }
            let left = self.difference[lag - 1];
            let center = self.difference[lag];
            let right = self.difference[lag + 1];
            let curvature = left - 2.0 * center + right;
            let offset = if curvature > 1e-20 {
                (0.5 * (left - right) / curvature).clamp(-0.5, 0.5)
            } else {
                0.0
            };
            offsets[lag] = offset;
            let residual = fractional_difference(&self.scratch, lag as f64 + offset, count);
            scores[lag] = self.normalized[lag] * residual / center.max(1e-20);
        }
        let best = scores[minimum_lag..=maximum_lag]
            .iter()
            .copied()
            .fold(f64::INFINITY, f64::min);
        // Comparing interpolated minima avoids both dominant-second-harmonic
        // mistakes and arbitrary suboctaves caused by integer-lag alignment.
        let acceptable = best * 1.3 + 0.004;
        let candidate = (minimum_lag..=maximum_lag).find(|&lag| scores[lag] <= acceptable);
        if best > 0.16 || candidate.is_none() {
            self.pitch_count = 0;
            self.reading = TunerReading::empty(TunerState::Unstable);
            self.reading.level_dbfs = self.recent_level;
            return;
        }
        let lag = candidate.unwrap();
        // Refine the physical period, not the sloped CMND denominator. Golden
        // section minimization removes the cent bias of a three-bin parabola,
        // especially on the high E string and fretted notes.
        let mut low = lag as f64 + offsets[lag] - 0.5;
        let mut high = lag as f64 + offsets[lag] + 0.5;
        const GOLDEN: f64 = 0.6180339887498948;
        let mut a = high - GOLDEN * (high - low);
        let mut b = low + GOLDEN * (high - low);
        let mut score_a = fractional_difference(&self.scratch, a, count);
        let mut score_b = fractional_difference(&self.scratch, b, count);
        for _ in 0..20 {
            if score_a < score_b {
                high = b;
                b = a;
                score_b = score_a;
                a = high - GOLDEN * (high - low);
                score_a = fractional_difference(&self.scratch, a, count);
            } else {
                low = a;
                a = b;
                score_a = score_b;
                b = low + GOLDEN * (high - low);
                score_b = fractional_difference(&self.scratch, b, count);
            }
        }
        let period = (low + high) * 0.5;
        let frequency = ANALYSIS_RATE / period;
        // A tiny cent-scale tolerance keeps the declared endpoints available
        // despite residual interpolation error; it does not extend the lag search.
        if !(MIN_HZ * 0.9999..=MAX_HZ * 1.0001).contains(&frequency) {
            self.pitch_count = 0;
            self.reading = TunerReading::empty(TunerState::Unstable);
            self.reading.level_dbfs = self.recent_level;
            return;
        }
        let log_frequency = frequency.log2();
        if self.pitch_count > 0 {
            let previous = self.pitches[(self.pitch_count - 1).min(2)];
            if ((log_frequency - previous) * 1200.0).abs() > 20.0 {
                self.pitch_count = 0;
            }
        }
        if self.pitch_count < 3 {
            self.pitches[self.pitch_count] = log_frequency;
            self.pitch_count += 1;
        } else {
            self.pitches.rotate_left(1);
            self.pitches[2] = log_frequency;
        }
        if self.pitch_count < 3 {
            self.reading = TunerReading::empty(TunerState::Listening);
            self.reading.level_dbfs = self.recent_level;
            return;
        }
        let mut ordered = self.pitches;
        ordered.sort_by(f64::total_cmp);
        let median = ordered[1];
        let spread = (ordered[2] - ordered[0]) * 1200.0;
        if spread > 20.0 {
            self.pitch_count = 0;
            self.reading = TunerReading::empty(TunerState::Unstable);
            self.reading.level_dbfs = self.recent_level;
            return;
        }
        self.smoothed_log_frequency = if self.reading.state == TunerState::Tracking {
            self.smoothed_log_frequency * 0.55 + median * 0.45
        } else {
            median
        };
        let frequency_hz = self.smoothed_log_frequency.exp2();
        let (midi_note, cents) =
            frequency_to_note(frequency_hz, self.settings.reference_hz).unwrap();
        self.reading = TunerReading {
            state: TunerState::Tracking,
            frequency_hz,
            midi_note,
            cents,
            confidence: (1.0 - scores[lag]).clamp(0.0, 1.0) as f32,
            level_dbfs: self.recent_level,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enabled() -> TunerSettings {
        TunerSettings {
            enabled: true,
            ..Default::default()
        }
    }

    fn harmonic_tone(rate: u32, frequency: f64, seconds: f64, decay: f64) -> Vec<f32> {
        (0..(rate as f64 * seconds) as usize)
            .map(|index| {
                let time = index as f64 / rate as f64;
                let phase = 2.0 * PI * frequency * time;
                let envelope = (-decay * time).exp();
                (envelope
                    * (0.12 * phase.sin()
                        + 0.43 * (2.0 * phase + 0.7).sin()
                        + 0.2 * (3.0 * phase - 0.1).sin()
                        + 0.06 * (5.0 * phase + 0.2).sin())) as f32
            })
            .collect()
    }

    fn measure(rate: u32, tone: &[f32], chunk: usize) -> TunerReading {
        let mut detector = TunerDetector::new(rate);
        detector.configure(enabled());
        for samples in tone.chunks(chunk) {
            detector.process(samples);
        }
        detector.latest()
    }

    #[test]
    fn sustained_open_strings_and_drop_tunings_are_sub_cent_at_actual_capture_rates() {
        for rate in [44_100, 48_000, 96_000] {
            for base in [
                55.0,
                61.73541266,
                73.41619198,
                82.40688923,
                110.0,
                146.83238396,
                196.0,
                246.94165063,
                329.62755691,
            ] {
                for detuning in [-21.3, -0.7, 0.0, 0.9, 18.4] {
                    let expected = base * (detuning / 1200.0_f64).exp2();
                    let tone = harmonic_tone(rate, expected, 0.55, 0.0);
                    let reading = measure(rate, &tone, 127);
                    let error = 1200.0 * (reading.frequency_hz / expected).log2();
                    assert_eq!(
                        reading.state,
                        TunerState::Tracking,
                        "{rate}Hz {expected}Hz {reading:?}"
                    );
                    assert!(
                        error.abs() < 0.5,
                        "{rate}Hz {expected}Hz error {error} {reading:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn stronger_second_harmonic_and_damped_guitar_keep_fundamental() {
        for frequency in [55.0, 82.71, 147.07, 247.31] {
            let tone = harmonic_tone(48_000, frequency, 0.55, 1.8);
            let reading = measure(48_000, &tone, 256);
            let error = 1200.0 * (reading.frequency_hz / frequency).log2();
            assert_eq!(reading.state, TunerState::Tracking, "{reading:?}");
            assert!(error.abs() < 0.5, "{frequency}Hz error {error} {reading:?}");
        }
    }

    #[test]
    fn fractional_periods_do_not_lock_to_integer_aligned_subharmonics() {
        // These periods sit between sample lags; an integer-only minimum score
        // spuriously chose one half/third/eighth of their actual frequencies.
        for rate in [44_100, 48_000, 96_000] {
            for frequency in [
                35.0,
                186.08312,
                198.09413,
                216.60783,
                246.72744,
                247.31,
                313.24212,
                329.627557,
                613.79099,
                659.255114,
                988.88196,
                1256.05491,
                1318.510228,
                1369.948223,
                1400.0,
            ] {
                let tone = harmonic_tone(rate, frequency, 0.4, 0.0);
                let reading = measure(rate, &tone, 256);
                let error = 1200.0 * (reading.frequency_hz / frequency).log2();
                assert_eq!(
                    reading.state,
                    TunerState::Tracking,
                    "{rate} {frequency} {reading:?}"
                );
                assert!(
                    error.abs() < 0.5,
                    "{rate} {frequency} error {error} {reading:?}"
                );
            }
        }
    }

    #[test]
    fn broadband_noise_over_played_strings_keeps_a_usable_cents_reading() {
        for frequency in [55.0, 82.406889, 329.627557] {
            let mut tone = harmonic_tone(48_000, frequency, 0.5, 0.0);
            let mut seed = 7_654_321_u32;
            for sample in &mut tone {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                *sample += (0.15 * (seed as f64 / u32::MAX as f64 * 2.0 - 1.0)) as f32;
            }
            let reading = measure(48_000, &tone, 127);
            let error = 1200.0 * (reading.frequency_hz / frequency).log2();
            assert_eq!(reading.state, TunerState::Tracking, "{reading:?}");
            assert!(error.abs() < 1.0, "{frequency}Hz error {error} {reading:?}");
        }
    }

    #[test]
    fn first_pitch_lock_is_within_a_musical_live_tuning_window() {
        for frequency in [55.0, 82.406889, 329.627557] {
            let mut detector = TunerDetector::new(48_000);
            detector.configure(enabled());
            let tone = harmonic_tone(48_000, frequency, 0.3, 0.0);
            let mut lock = None;
            for (index, samples) in tone.chunks(480).enumerate() {
                if detector.process(samples).state == TunerState::Tracking {
                    lock = Some((index + 1) as f64 * 0.01);
                    break;
                }
            }
            assert!(
                lock.is_some_and(|seconds| seconds <= 0.18),
                "{frequency}Hz lock {lock:?}"
            );
        }
    }

    #[test]
    fn analysis_does_not_depend_on_callback_chunk_boundaries() {
        let tone = harmonic_tone(44_100, 83.0017, 0.6, 0.9);
        let a = measure(44_100, &tone, 1);
        for chunk in [47, 128, 441, tone.len()] {
            assert_eq!(a, measure(44_100, &tone, chunk));
        }
    }

    #[test]
    fn silence_noise_and_non_finite_data_never_hold_old_pitch() {
        let mut detector = TunerDetector::new(48_000);
        detector.configure(enabled());
        detector.process(&harmonic_tone(48_000, 82.71, 0.4, 0.0));
        assert_eq!(detector.latest().state, TunerState::Tracking);
        let silent = vec![0.0; 4800];
        assert_eq!(detector.process(&silent).state, TunerState::Silence);
        assert_eq!(detector.latest().frequency_hz, 0.0);
        let mut seed = 123456789_u32;
        let noise: Vec<f32> = (0..24_000)
            .map(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                (seed as f64 / u32::MAX as f64 * 0.4 - 0.2) as f32
            })
            .collect();
        assert_eq!(detector.process(&noise).state, TunerState::Unstable);
        assert_eq!(detector.latest().frequency_hz, 0.0);
        assert_eq!(detector.process(&[f32::NAN]).state, TunerState::Unstable);
        assert_eq!(detector.latest().frequency_hz, 0.0);
    }

    #[test]
    fn calibration_changes_targets_and_source_changes_clear_history() {
        let (note, cents) = frequency_to_note(442.0, 442.0).unwrap();
        assert_eq!(note, 69);
        assert!(cents.abs() < 1e-10);
        assert_eq!(note_name(40), "E2");
        assert_eq!(note_name(33), "A1");
        assert_eq!(note_name(-1), "B-2");
        assert!(frequency_to_note(f64::NAN, 440.0).is_none());
        assert!(frequency_to_note(0.0, 440.0).is_none());
        assert!(frequency_to_note(440.0, f64::INFINITY).is_none());
        let mut detector = TunerDetector::new(48_000);
        detector.configure(enabled());
        detector.process(&harmonic_tone(48_000, 82.71, 0.4, 0.0));
        assert_eq!(detector.latest().state, TunerState::Tracking);
        detector.configure(TunerSettings {
            source: TunerSource::Input2,
            ..enabled()
        });
        assert_eq!(detector.latest().state, TunerState::Listening);
        assert_eq!(detector.latest().frequency_hz, 0.0);
        detector.configure(TunerSettings::default());
        assert_eq!(
            detector
                .process(&harmonic_tone(48_000, 82.71, 0.4, 0.0))
                .state,
            TunerState::Silence
        );
        assert_eq!(
            TunerSettings {
                reference_hz: f64::NAN,
                ..enabled()
            }
            .sanitized()
            .reference_hz,
            440.0
        );
    }
}
