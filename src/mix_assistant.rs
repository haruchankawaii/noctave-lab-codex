//! Offline, explainable mix measurements and explicitly selected corrections.
//!
//! Streams are post-track FX/fader/pan and post-master FX, before the safety
//! clamp. Only 100 ms energy summaries are retained, never programme PCM.
//! Stereo integrated loudness implements ITU-R BS.1770-5 Annex 1 at 48 kHz:
//! https://www.itu.int/dms_pubrec/itu-r/rec/bs/R-REC-BS.1770-5-202311-I!!PDF-E.pdf
//! It uses the published K filters, overlapping 400 ms blocks and -70/-10 LU
//! gates. It is not a true-peak or certified EBU-mode meter. Other sample rates
//! deliberately omit LUFS instead of relabelling ordinary RMS as loudness.
use crate::effects::{AudioEffect, EffectKind, EffectSettings, EqBand, EqFilter};
use crate::model::{ClipContent, Project, Track};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use uuid::Uuid;

pub const MAX_ANALYSIS_SECONDS: f64 = 120.0;
pub const BAND_LABELS: [&str; 8] = [
    "Below 80 Hz",
    "80–200 Hz",
    "200–500 Hz",
    "500–1200 Hz",
    "1.2–3 kHz",
    "3–6 kHz",
    "6–12 kHz",
    "Above 12 kHz",
];
pub const BAND_CENTRES: [f32; 8] = [50.0, 125.0, 315.0, 780.0, 1900.0, 4200.0, 8500.0, 15000.0];
const MAX_TRACKS: usize = 128;
const ANALYSIS_VERSION: u32 = 2;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MixSettings {
    pub start_beat: f64,
    pub length_beats: f64,
    pub selected_track: Option<Uuid>,
    pub target_peak_db: f32,
}
impl Default for MixSettings {
    fn default() -> Self {
        Self {
            start_beat: 0.0,
            length_beats: 16.0,
            selected_track: None,
            target_peak_db: -6.0,
        }
    }
}
impl MixSettings {
    pub fn validate(&self) -> Result<(), String> {
        if !self.start_beat.is_finite()
            || self.start_beat < 0.0
            || !self.length_beats.is_finite()
            || self.length_beats <= 0.0
            || !self.end_beat().is_finite()
            || self.end_beat() <= self.start_beat
        {
            return Err("Mix analysis needs a finite, positive beat range".into());
        }
        if !self.target_peak_db.is_finite() || !(-24.0..=-1.0).contains(&self.target_peak_db) {
            return Err("Mix headroom target must be between -24 and -1 dBFS".into());
        }
        Ok(())
    }
    pub fn end_beat(&self) -> f64 {
        self.start_beat + self.length_beats
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MixLocks {
    pub gain: bool,
    pub eq: bool,
    pub compression: bool,
    pub pan: bool,
}

impl MixLocks {
    /// Active lanes own the rendered value. A fader edit would be inaudible there.
    pub(crate) fn for_track(track: &Track) -> Self {
        use crate::automation::AutomationTarget::{Pan, Volume};
        let mut locks = track.mix_locks;
        for lane in &track.automation {
            if !lane.bypassed && !lane.points.is_empty() {
                locks.gain |= lane.target == Volume;
                locks.pan |= lane.target == Pan;
            }
        }
        locks
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MixMetrics {
    pub peak_db: Option<f32>,
    pub rms_db: Option<f32>,
    pub loudness_lufs: Option<f32>,
    pub crest_db: Option<f32>,
    pub correlation: Option<f32>,
    /// Side energy divided by total mid+side energy, in [0, 1].
    pub stereo_width: f32,
    /// Normalized energy of the eight coarse filter-bank bands.
    pub bands: [f32; 8],
    /// Mean stereo RMS of 100 ms windows above -65 dBFS and no more than
    /// 25 dB below the highest window RMS; a single sample cannot set this gate.
    pub active_rms_db: Option<f32>,
}

/// Offline measured profile of an imported or session reference audio track.
/// Stored as lightweight measurements rather than duplicating programme PCM.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReferenceProfile {
    pub name: String,
    pub source_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_offset_seconds: Option<f64>,
    pub source_sample_rate: u32,
    pub duration_seconds: f64,
    pub metrics: MixMetrics,
    pub estimated_true_peak_db: Option<f32>,
}

impl ReferenceProfile {
    pub fn validate(&self) -> Result<(), String> {
        if self.name.trim().is_empty() || self.source_sample_rate == 0 {
            return Err("Reference profile is missing source metadata".into());
        }
        if !self.duration_seconds.is_finite() || self.duration_seconds <= 0.0 {
            return Err("Reference duration must be finite and positive".into());
        }
        if self.source_offset_seconds.is_some_and(|offset| !offset.is_finite() || offset < 0.0) {
            return Err("Reference source offset must be finite and nonnegative".into());
        }
        if !self.metrics.stereo_width.is_finite()
            || self.metrics.bands.iter().any(|v| !v.is_finite() || *v < 0.0)
        {
            return Err("Reference profile contains non-finite measurements".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct TrackAnalysis {
    pub track: Uuid,
    pub name: String,
    pub metrics: MixMetrics,
}
#[derive(Clone, Debug, PartialEq)]
pub enum MixChange {
    Gain {
        delta_db: f32,
    },
    Eq {
        frequency_hz: f32,
        gain_db: f32,
        q: f32,
    },
    Compression {
        threshold_db: f32,
        ratio: f32,
        attack_ms: f32,
        release_ms: f32,
    },
    Pan {
        pan: f32,
    },
}
impl MixChange {
    pub fn locked(&self, locks: MixLocks) -> bool {
        match self {
            Self::Gain { .. } => locks.gain,
            Self::Eq { .. } => locks.eq,
            Self::Compression { .. } => locks.compression,
            Self::Pan { .. } => locks.pan,
        }
    }
}
#[derive(Clone, Debug)]
pub struct MixSuggestion {
    pub id: usize,
    pub track: Option<Uuid>,
    pub title: String,
    pub reason: String,
    pub change: MixChange,
}
impl MixSuggestion {
    pub(crate) fn protected(&self, project: &Project) -> bool {
        let locks = match self.track {
            Some(id) => {
                let Some(track) = project.find_track(id) else { return true };
                MixLocks::for_track(track)
            }
            None => project.master_mix_locks,
        };
        self.change.locked(locks)
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct MaskingPair {
    pub left: Uuid,
    pub right: Uuid,
    pub band: usize,
    pub windows: usize,
    /// Mean shared normalized band energy in qualified simultaneous windows.
    /// This is a coarse overlap indicator, not a calibrated perceptual score.
    pub overlap: f32,
}
#[derive(Clone, Debug)]
pub struct MixReport {
    /// The app supplies input_signature, including file metadata, at publication.
    pub signature: String,
    pub settings: MixSettings,
    pub sample_rate: u32,
    pub tracks: Vec<TrackAnalysis>,
    pub master: MixMetrics,
    /// Measured audible pairs, independent of suggestion scope and mix locks.
    pub masking: Vec<MaskingPair>,
    pub suggestions: Vec<MixSuggestion>,
    pub notes: Vec<String>,
}

#[derive(Clone, Copy, Default)]
struct WindowEnergy {
    count: u64,
    power: f64,
    k_power: f64,
    bands: [f64; 8],
}

#[derive(Clone, Copy)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    z: [f64; 2],
}
impl Biquad {
    fn coefficients(b: [f64; 3], a: [f64; 2]) -> Self {
        Self { b, a, z: [0.0; 2] }
    }
    fn low_pass(hz: f64, rate: u32) -> Self {
        let omega = std::f64::consts::TAU * hz.min(rate as f64 * 0.45) / rate as f64;
        let cos = omega.cos();
        let alpha = omega.sin() / std::f64::consts::SQRT_2;
        let denominator = 1.0 + alpha;
        Self::coefficients(
            [
                (1.0 - cos) * 0.5 / denominator,
                (1.0 - cos) / denominator,
                (1.0 - cos) * 0.5 / denominator,
            ],
            [-2.0 * cos / denominator, (1.0 - alpha) / denominator],
        )
    }
    fn process(&mut self, input: f64) -> f64 {
        let output = self.b[0] * input + self.z[0];
        self.z[0] = self.b[1] * input - self.a[0] * output + self.z[1];
        self.z[1] = self.b[2] * input - self.a[1] * output;
        output
    }
}

struct Accumulator {
    rate: u32,
    cursor: u64,
    peak: f64,
    left: f64,
    right: f64,
    cross: f64,
    windows: Vec<WindowEnergy>,
    // Each channel is filtered independently, retaining opposite-polarity energy.
    bands: [[Biquad; 7]; 2],
    band_cuts: usize,
    k: [[Biquad; 2]; 2],
}
impl Accumulator {
    fn new(rate: u32) -> Self {
        let cutoffs = [80.0, 200.0, 500.0, 1200.0, 3000.0, 6000.0, 12000.0];
        let band_cuts = cutoffs.iter().filter(|hz| **hz < rate as f64 * 0.5).count();
        let low = cutoffs.map(|hz| Biquad::low_pass(hz, rate));
        let k = [
            Biquad::coefficients(
                [
                    1.535_124_859_586_97,
                    -2.691_696_189_406_38,
                    1.198_392_810_852_85,
                ],
                [-1.690_659_293_182_41, 0.732_480_774_215_85],
            ),
            Biquad::coefficients(
                [1.0, -2.0, 1.0],
                [-1.990_047_454_833_98, 0.990_072_250_366_21],
            ),
        ];
        Self {
            rate,
            cursor: 0,
            peak: 0.0,
            left: 0.0,
            right: 0.0,
            cross: 0.0,
            windows: Vec::new(),
            bands: [low; 2],
            band_cuts,
            k: [k; 2],
        }
    }
    fn sample(&mut self, frame: [f32; 2]) {
        let index = (self.cursor * 10 / self.rate as u64) as usize;
        if self.windows.len() <= index {
            self.windows.resize(index + 1, WindowEnergy::default());
        }
        let window = &mut self.windows[index];
        let [left, right] = frame.map(f64::from);
        self.peak = self.peak.max(left.abs()).max(right.abs());
        self.left += left * left;
        self.right += right * right;
        self.cross += left * right;
        window.count += 1;
        window.power += (left * left + right * right) * 0.5;
        for (channel, input) in [left, right].into_iter().enumerate() {
            let mut previous = 0.0;
            for (band, filter) in self.bands[channel]
                .iter_mut()
                .take(self.band_cuts)
                .enumerate()
            {
                let low = filter.process(input);
                window.bands[band] += (low - previous).powi(2) * 0.5;
                previous = low;
            }
            // At low sample rates the residual belongs to the highest band
            // below Nyquist, never to an impossible >12 kHz band.
            window.bands[self.band_cuts] += (input - previous).powi(2) * 0.5;
            if self.rate == 48_000 {
                let shelf = self.k[channel][0].process(input);
                let weighted = self.k[channel][1].process(shelf);
                // Stereo G_L=G_R=1; unlike RMS, channels are summed, not averaged.
                window.k_power += weighted * weighted;
            }
        }
        self.cursor += 1;
    }
    fn pad_to(&mut self, end: u64) {
        if self
            .bands
            .iter()
            .flatten()
            .chain(self.k.iter().flatten())
            .all(|filter| filter.z == [0.0; 2])
        {
            // An unobserved/muted track has no filter tail. Count silent samples
            // per time window directly, rather than processing millions of zeros.
            while self.cursor < end {
                let index = (self.cursor * 10 / self.rate as u64) as usize;
                if self.windows.len() <= index {
                    self.windows.resize(index + 1, WindowEnergy::default());
                }
                let boundary = ((index as u64 + 1) * self.rate as u64).div_ceil(10);
                let next = boundary.min(end);
                self.windows[index].count += next - self.cursor;
                self.cursor = next;
            }
            return;
        }
        while self.cursor < end {
            self.sample([0.0; 2]);
        }
    }
    fn metrics(&self) -> MixMetrics {
        let peak_db = amplitude_db(self.peak);
        let rms_db = if self.cursor > 0 {
            power_db((self.left + self.right) / (2.0 * self.cursor as f64))
        } else {
            None
        };
        let correlation = if self.left > 0.0 && self.right > 0.0 {
            Some((self.cross / (self.left.sqrt() * self.right.sqrt())).clamp(-1.0, 1.0) as f32)
        } else {
            None
        };
        let total = self.left + self.right;
        let stereo_width = if total > 0.0 {
            ((total - 2.0 * self.cross) / (2.0 * total)).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        let mut energies = [0.0; 8];
        for window in &self.windows {
            for (sum, energy) in energies.iter_mut().zip(window.bands) {
                *sum += energy;
            }
        }
        let sum: f64 = energies.iter().sum();
        let bands = if sum > 0.0 {
            energies.map(|value| (value / sum) as f32)
        } else {
            [0.0; 8]
        };
        let highest_window = self
            .windows
            .iter()
            .filter(|window| window.count > 0)
            .filter_map(|window| power_db(window.power / window.count as f64))
            .max_by(f32::total_cmp);
        let gate = highest_window.map_or(-65.0, |rms| (rms - 25.0).max(-65.0));
        let mut active_power = 0.0;
        let mut active_count = 0;
        for window in &self.windows {
            if window.count > 0
                && power_db(window.power / window.count as f64).is_some_and(|db| db > gate)
            {
                active_power += window.power;
                active_count += window.count;
            }
        }
        let active_rms_db = if active_count > 0 {
            power_db(active_power / active_count as f64)
        } else {
            None
        };
        MixMetrics {
            peak_db,
            rms_db,
            loudness_lufs: self.integrated_loudness(),
            crest_db: peak_db.zip(rms_db).map(|(peak, rms)| (peak - rms).max(0.0)),
            correlation,
            stereo_width,
            bands,
            active_rms_db,
        }
    }
    fn integrated_loudness(&self) -> Option<f32> {
        if self.rate != 48_000 {
            return None;
        }
        let mut blocks = Vec::new();
        for windows in self.windows.windows(4) {
            // Discard incomplete final blocks, as specified in BS.1770 Annex 1.
            if windows.iter().all(|window| window.count == 4800) {
                let power = windows.iter().map(|window| window.k_power).sum::<f64>() / 19_200.0;
                if loudness(power).is_some_and(|value| value > -70.0) {
                    blocks.push(power);
                }
            }
        }
        if blocks.is_empty() {
            return None;
        }
        let absolute = blocks.iter().sum::<f64>() / blocks.len() as f64;
        let relative = loudness(absolute)? - 10.0;
        let kept: Vec<_> = blocks
            .into_iter()
            .filter(|power| loudness(*power).is_some_and(|value| value > relative))
            .collect();
        if kept.is_empty() {
            None
        } else {
            loudness(kept.iter().sum::<f64>() / kept.len() as f64)
        }
    }
}
fn amplitude_db(value: f64) -> Option<f32> {
    (value > 0.0 && value.is_finite()).then(|| (20.0 * value.log10()) as f32)
}
fn power_db(value: f64) -> Option<f32> {
    (value > 0.0 && value.is_finite()).then(|| (10.0 * value.log10()) as f32)
}
fn loudness(power: f64) -> Option<f32> {
    power_db(power).map(|db| db - 0.691)
}

// Four phases of the 12-tap interpolation FIR published in BS.1770-5 Annex 2.
// Floating-point accumulation needs no initial integer headroom attenuation.
const TRUE_PEAK_FIR: [[f64; 4]; 12] = [
    [
        0.0017089843750,
        -0.0291748046875,
        -0.0189208984375,
        -0.0083007812500,
    ],
    [
        0.0109863281250,
        0.0292968750000,
        0.0330810546875,
        0.0148925781250,
    ],
    [
        -0.0196533203125,
        -0.0517578125000,
        -0.0582275390625,
        -0.0266113281250,
    ],
    [
        0.0332031250000,
        0.0891113281250,
        0.1015625000000,
        0.0476074218750,
    ],
    [
        -0.0594482421875,
        -0.1665039062500,
        -0.2003173828125,
        -0.1022949218750,
    ],
    [
        0.1373291015625,
        0.4650878906250,
        0.7797851562500,
        0.9721679687500,
    ],
    [
        0.9721679687500,
        0.7797851562500,
        0.4650878906250,
        0.1373291015625,
    ],
    [
        -0.1022949218750,
        -0.2003173828125,
        -0.1665039062500,
        -0.0594482421875,
    ],
    [
        0.0476074218750,
        0.1015625000000,
        0.0891113281250,
        0.0332031250000,
    ],
    [
        -0.0266113281250,
        -0.0582275390625,
        -0.0517578125000,
        -0.0196533203125,
    ],
    [
        0.0148925781250,
        0.0330810546875,
        0.0292968750000,
        0.0109863281250,
    ],
    [
        -0.0083007812500,
        -0.0189208984375,
        -0.0291748046875,
        0.0017089843750,
    ],
];

/// BS.1770-5 Annex 2 four-phase FIR intersample true-peak estimator at 48 kHz.
#[derive(Clone, Default)]
pub struct TruePeakEstimator {
    history: [[f64; 2]; 12],
    position: usize,
    maximum: f64,
}

impl TruePeakEstimator {
    /// Pushes one stereo frame into the BS.1770-5 4x polyphase FIR and returns
    /// the reconstructed linear magnitude peak across both channels and all four phases.
    /// Zero heap allocation; safe for the real-time audio thread.
    pub fn push_step_peak(&mut self, frame: [f32; 2]) -> f32 {
        self.step(frame, false)
    }

    /// Upper bound for the reconstructed peak when individual FIR inputs may be attenuated.
    /// Opposite-polarity contributions cannot be assumed to cancel across a gain change.
    pub(crate) fn limiter_step_bound(&mut self, frame: [f32; 2]) -> f32 {
        self.step(frame, true)
    }

    fn step(&mut self, frame: [f32; 2], bound_attenuation: bool) -> f32 {
        let clean_frame = [
            if frame[0].is_finite() { frame[0] } else { 0.0 },
            if frame[1].is_finite() { frame[1] } else { 0.0 },
        ];
        self.history[self.position] = clean_frame.map(f64::from);
        let mut step_max = f64::from(clean_frame[0].abs().max(clean_frame[1].abs()));
        let mut outputs = [[0.0_f64; 2]; 4];
        let mut magnitudes = [[0.0_f64; 2]; 4];
        for (tap, coefficients) in TRUE_PEAK_FIR.iter().enumerate() {
            let sample = self.history[(self.position + 12 - tap) % 12];
            for (phase, coefficient) in coefficients.iter().enumerate() {
                for (channel, &value) in sample.iter().enumerate() {
                    let part = value * coefficient;
                    outputs[phase][channel] += part;
                    if bound_attenuation { magnitudes[phase][channel] += part.abs(); }
                }
            }
        }
        for (output, magnitude) in outputs.iter().zip(magnitudes) {
            for (&sum, absolute_sum) in output.iter().zip(magnitude) {
                let peak = if bound_attenuation { (absolute_sum + sum.abs()) * 0.5 } else { sum.abs() };
                step_max = step_max.max(peak);
            }
        }
        self.position = (self.position + 1) % 12;
        step_max as f32
    }

    pub fn push(&mut self, frame: [f32; 2]) {
        let step_max = self.push_step_peak(frame);
        self.maximum = self.maximum.max(f64::from(step_max));
    }

    pub fn reset(&mut self) {
        self.history.fill([0.0; 2]);
        self.position = 0;
        self.maximum = 0.0;
    }

    pub fn finish(mut self) -> Option<f32> {
        // Flush interpolation history so a late peak isn't omitted.
        for _ in 0..12 {
            self.push([0.0; 2]);
        }
        (self.maximum > 0.0 && self.maximum.is_finite())
            .then(|| (20.0 * self.maximum.log10()) as f32)
    }
}

/// Linearly blends `base` toward `target` using `strength` clamped to `[0.0, 1.0]`.
pub fn blend_f32(base: f32, target: f32, strength: f32) -> f32 {
    let t = strength.clamp(0.0, 1.0);
    base + (target - base) * t
}

/// Windowed-sinc stereo resampler targeting 48 kHz so non-48 kHz reference
/// recordings obtain accurate BS.1770 LUFS, 8-band energy, and 4x true-peak metrics.
pub fn resample_stereo_to_48k(samples: &[[f32; 2]], src_rate: u32) -> Vec<[f32; 2]> {
    resample_stereo(samples, src_rate, 48_000)
}

pub(crate) fn resample_stereo(samples: &[[f32; 2]], src_rate: u32, dst_rate: u32) -> Vec<[f32; 2]> {
    if src_rate == dst_rate || src_rate == 0 || samples.is_empty() {
        return samples.to_vec();
    }
    let ratio = src_rate as f64 / f64::from(dst_rate);
    let radius = (12.0 * ratio.max(1.0)).ceil() as isize;
    let cutoff = 0.45 * (1.0 / ratio).min(1.0);
    let output_count = (samples.len() as f64 / ratio).ceil().max(1.0) as usize;
    let mut output = Vec::with_capacity(output_count);
    let mut kernels = HashMap::<u64, Vec<f64>>::new();
    let len = samples.len() as isize;

    for index in 0..output_count {
        let position = index as f64 * ratio;
        let center = position.floor() as isize;
        let fraction = position - center as f64;
        let key = (fraction * 1_000_000.0).round() as u64;
        let kernel = kernels.entry(key).or_insert_with(|| {
            let mut weights = Vec::with_capacity((2 * radius + 1) as usize);
            let mut sum = 0.0;
            let r_f = radius as f64;
            for offset in -radius..=radius {
                let x = offset as f64 - fraction;
                let sinc = if x.abs() < 1e-12 {
                    2.0 * cutoff
                } else {
                    (2.0 * std::f64::consts::PI * cutoff * x).sin() / (std::f64::consts::PI * x)
                };
                let norm = (x / r_f).clamp(-1.0, 1.0);
                let window = 0.5 * (1.0 + (std::f64::consts::PI * norm).cos());
                let w = sinc * window;
                weights.push(w);
                sum += w;
            }
            if sum.abs() > 1e-12 {
                for w in &mut weights {
                    *w /= sum;
                }
            }
            weights
        });

        let mut acc = [0.0_f64; 2];
        for (k_idx, offset) in (-radius..=radius).enumerate() {
            let sample_idx = (center + offset).clamp(0, len - 1) as usize;
            let w = kernel[k_idx];
            acc[0] += f64::from(samples[sample_idx][0]) * w;
            acc[1] += f64::from(samples[sample_idx][1]) * w;
        }
        output.push([acc[0] as f32, acc[1] as f32]);
    }
    output
}

struct TempFileGuard(PathBuf);
impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Loads a reference audio file offline using native WAV decoding (`load_wave`),
/// falling back gracefully to `ffmpeg` (when installed) for MP3/FLAC/OGG/M4A.
pub fn load_reference_wave(path: &Path) -> Result<crate::model::WaveData, String> {
    const MAX_FILE_BYTES: u64 = 512 * 1024 * 1024;
    let meta = std::fs::metadata(path)
        .map_err(|e| format!("Cannot read reference file {}: {e}", path.display()))?;
    if !meta.is_file() {
        return Err("Reference path is not a regular file".into());
    }
    if meta.len() > MAX_FILE_BYTES {
        return Err("Reference audio file must be 512 MB or smaller".into());
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if ext == "wav" {
        return crate::model::load_wave(path);
    }
    if let Ok(wave) = crate::model::load_wave(path) {
        return Ok(wave);
    }
    if !["mp3", "flac", "ogg", "m4a", "aac", "aif", "aiff", "wma"].contains(&ext.as_str()) {
        return Err(format!(
            "Unsupported reference format '.{ext}'; choose WAV, FLAC, MP3, OGG, or M4A"
        ));
    }
    let tmp_path = std::env::temp_dir().join(format!("noctave-ref-{}.wav", Uuid::new_v4()));
    let _guard = TempFileGuard(tmp_path.clone());
    let mut cmd = std::process::Command::new("ffmpeg");
    cmd.args([
        "-v",
        "error",
        "-nostdin",
        "-y",
        "-t",
        "1200",
        "-i",
    ])
    .arg(path)
    .args(["-f", "wav", "-acodec", "pcm_f32le", "-ar", "48000", "-ac", "2"])
    .arg(&tmp_path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let output = cmd.output().map_err(|_| {
        format!("Cannot decode .{ext} reference directly; use WAV or install ffmpeg on PATH")
    })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr.trim();
        return Err(if detail.is_empty() {
            format!("ffmpeg could not decode reference audio ({})", path.display())
        } else {
            format!("Reference audio decode failed: {detail}")
        });
    }
    crate::model::load_wave(&tmp_path)
}

/// Computes offline 8-band spectrum, BS.1770-5 gated LUFS, crest factor,
/// stereo width, and 4x true-peak metrics from decoded audio frames.
pub fn analyze_reference_wave(
    name: impl Into<String>,
    source_path: Option<String>,
    wave: &crate::model::WaveData,
) -> Result<ReferenceProfile, String> {
    let (metrics, estimated_true_peak_db) = measure_reference(&wave.samples, wave.sample_rate)?;
    let duration_seconds = wave.samples.len() as f64 / f64::from(wave.sample_rate);
    let raw_name = name.into();
    let clean_name = if raw_name.trim().is_empty() {
        "Reference Audio".to_string()
    } else {
        raw_name
    };
    let profile = ReferenceProfile {
        name: clean_name,
        source_path,
        source_offset_seconds: None,
        source_sample_rate: wave.sample_rate,
        duration_seconds,
        metrics,
        estimated_true_peak_db,
    };
    profile.validate()?;
    Ok(profile)
}

pub(crate) fn measure_reference(
    samples: &[[f32; 2]],
    sample_rate: u32,
) -> Result<(MixMetrics, Option<f32>), String> {
    if !(8_000..=384_000).contains(&sample_rate) {
        return Err("Reference audio sample rate must be between 8 and 384 kHz".into());
    }
    if samples.is_empty() {
        return Err("Reference audio file contains no samples".into());
    }
    if samples
        .iter()
        .flatten()
        .any(|sample| !sample.is_finite())
    {
        return Err("Reference audio contains non-finite samples".into());
    }
    let duration_seconds = samples.len() as f64 / f64::from(sample_rate);
    if !duration_seconds.is_finite() || duration_seconds > 1200.0 {
        return Err("Reference audio exceeds the 20-minute offline analysis limit".into());
    }
    let frames_48k = resample_stereo_to_48k(samples, sample_rate);
    let mut acc = Accumulator::new(48_000);
    let mut tp = TruePeakEstimator::default();
    for frame in &frames_48k {
        acc.sample(*frame);
        tp.push(*frame);
    }
    Ok((acc.metrics(), tp.finish()))
}

/// Offline loader + analyzer entry point for reference files on disk.
pub fn analyze_reference_clip(path: &Path, name: String, offset: f64, duration: f64) -> Result<ReferenceProfile, String> {
    if duration > 1200.0 {
        return Err("Reference audio exceeds the 20-minute offline analysis limit".into());
    }
    let wave = crate::model::load_wave_window(path, Some((offset, duration)))?;
    let mut profile = analyze_reference_wave(name, Some(path.to_string_lossy().into_owned()), &wave)?;
    profile.source_offset_seconds = Some(offset);
    Ok(profile)
}

pub fn analyze_reference_file(path: impl AsRef<Path>) -> Result<ReferenceProfile, String> {
    let path = path.as_ref();
    let wave = load_reference_wave(path)?;
    let display_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("Reference Audio")
        .to_string();
    analyze_reference_wave(display_name, Some(path.to_string_lossy().into_owned()), &wave)
}

/// Computes bounded per-band EQ deltas `(band_index, frequency_hz, filter, gain_db, q)`
/// aligning `mix` spectral distribution toward `reference`, weighted by `match_strength`.
/// Sorted by largest absolute adjustment first.
pub fn compute_reference_eq_bands(
    mix: &MixMetrics,
    reference: &MixMetrics,
    match_strength: f32,
    allow_boost: bool,
) -> Vec<(usize, f32, EqFilter, f32, f32)> {
    let strength = match_strength.clamp(0.0, 1.0);
    if strength <= 0.0 {
        return Vec::new();
    }
    let mix_total: f32 = mix.bands.iter().sum();
    let ref_total: f32 = reference.bands.iter().sum();
    if mix_total <= 0.0 || ref_total <= 0.0 {
        return Vec::new();
    }
    let mut corrections = Vec::new();
    for (idx, (&mix_e, &ref_e)) in mix.bands.iter().zip(&reference.bands).enumerate() {
        if mix_e < 1e-4 && ref_e < 1e-4 {
            continue;
        }
        let ratio = ref_e.max(1e-4) / mix_e.max(1e-4);
        let raw_db = 10.0 * ratio.log10();
        let scaled = raw_db * strength * 0.65;
        let max_cut = -4.5;
        let max_boost = if allow_boost { 3.0 } else { 0.0 };
        let clamped = scaled.clamp(max_cut, max_boost);
        if clamped.abs() < 0.45 {
            continue;
        }
        let filter = if allow_boost && idx == 0 {
            EqFilter::LowShelf
        } else if allow_boost && idx == 7 {
            EqFilter::HighShelf
        } else {
            EqFilter::Bell
        };
        corrections.push((idx, BAND_CENTRES[idx], filter, clamped, 0.85));
    }
    corrections.sort_by(|a, b| b.3.abs().total_cmp(&a.3.abs()));
    corrections
}

pub struct MixAnalyzer {
    project: Project,
    settings: MixSettings,
    rate: u32,
    max_frames: u64,
    span_frames: u64,
    tracks: HashMap<Uuid, Accumulator>,
    master: Accumulator,
    invalid: bool,
    notes: Vec<String>,
}
impl MixAnalyzer {
    pub fn new(
        project: &Project,
        settings: &MixSettings,
        sample_rate: u32,
    ) -> Result<Self, String> {
        project.validate()?;
        settings.validate()?;
        if !(8000..=384_000).contains(&sample_rate) {
            return Err("Mix analysis supports sample rates from 8 to 384 kHz".into());
        }
        if project.tracks.len() > MAX_TRACKS {
            return Err(format!("Analyze a project of at most {MAX_TRACKS} tracks"));
        }
        if settings
            .selected_track
            .is_some_and(|id| project.find_track(id).is_none())
        {
            return Err("The selected analysis track no longer exists".into());
        }
        let start_seconds = project.seconds_at_beat(settings.start_beat);
        let end_seconds = project.seconds_at_beat(settings.end_beat());
        let seconds = end_seconds - start_seconds;
        if !seconds.is_finite()
            || !start_seconds.is_finite()
            || !end_seconds.is_finite()
            || end_seconds > 1200.0
            || !(0.0..=MAX_ANALYSIS_SECONDS + 1e-9).contains(&seconds)
            || seconds == 0.0
        {
            return Err(
                "Mix analysis supports up to 120 seconds within the first twenty minutes; shorten the beat range".into(),
            );
        }
        let tracks = project
            .tracks
            .iter()
            .map(|track| track.id)
            .chain(project.routing.buses.iter().map(|bus| bus.id))
            .map(|id| (id, Accumulator::new(sample_rate)))
            .collect();
        let mut notes = vec![
            "Peak is sample peak, not true peak. Spectrum is a coarse eight-band filter-bank measurement, not a calibrated FFT display.".into(),
            "Masking and placement are conservative listening hypotheses based on simultaneous 100 ms windows; review and audition each correction.".into(),
        ];
        if sample_rate != 48_000 {
            notes.push("Integrated LUFS is available at 48 kHz only; RMS at this rate is not labelled LUFS.".into());
        }
        if !project.routing.is_empty() {
            notes.push("Routed measurements describe actual terminal channels feeding Master: direct tracks, groups and returns. Grouped children are not counted again. Shared bus/sidechain processing stays active. Bus measurements are diagnostic; automatic bus corrections are not offered.".into());
        }
        // Match the renderer's absolute sample boundaries, rather than rounding
        // the duration independently (which can demand one nonexistent sample).
        let first = (start_seconds * sample_rate as f64).ceil() as u64;
        let end = (end_seconds * sample_rate as f64).ceil() as u64;
        let span_frames = end.saturating_sub(first);
        if span_frames == 0 {
            return Err("The analysis range contains no output samples".into());
        }
        Ok(Self {
            project: project.clone(),
            settings: settings.clone(),
            rate: sample_rate,
            max_frames: span_frames + sample_rate as u64 * 30,
            span_frames,
            tracks,
            master: Accumulator::new(sample_rate),
            invalid: false,
            notes,
        })
    }
    /// Each stream uses offsets relative to the requested range. Gaps are silence;
    /// overlapping/out-of-order submissions invalidate corrections rather than
    /// double-counting energy. At most 30 seconds of actual FX/instrument tail
    /// beyond the requested range are accepted; no unobserved tail is invented.
    pub fn push(&mut self, track: Option<Uuid>, offset_frames: u64, frames: &[[f32; 2]]) {
        if frames.is_empty() {
            return;
        }
        let Some(end) = offset_frames.checked_add(frames.len() as u64) else {
            self.invalid = true;
            return;
        };
        if end > self.max_frames || frames.iter().flatten().any(|value| !value.is_finite()) {
            self.invalid = true;
            return;
        }
        let accumulator = match track {
            Some(id) => match self.tracks.get_mut(&id) {
                Some(value) => value,
                None => {
                    self.invalid = true;
                    return;
                }
            },
            None => &mut self.master,
        };
        if offset_frames < accumulator.cursor {
            self.invalid = true;
            return;
        }
        accumulator.pad_to(offset_frames);
        if frames.iter().flatten().all(|sample| *sample == 0.0)
            && accumulator
                .bands
                .iter()
                .flatten()
                .chain(accumulator.k.iter().flatten())
                .all(|filter| filter.z == [0.0; 2])
        {
            accumulator.pad_to(end);
            return;
        }
        for frame in frames {
            accumulator.sample(*frame);
        }
    }
    pub fn finish(mut self) -> MixReport {
        if self.master.cursor < self.span_frames {
            self.invalid = true;
        }
        // Every stream shares the same span, including silent arrangement gaps
        // and only the tails actually supplied by the renderer.
        let observed: HashSet<_> = self
            .tracks
            .iter()
            .filter_map(|(&id, track)| (track.cursor > 0).then_some(id))
            .collect();
        let end = self
            .tracks
            .values()
            .map(|track| track.cursor)
            .fold(self.master.cursor.max(self.span_frames), u64::max);
        for track in self.tracks.values_mut() {
            track.pad_to(end);
        }
        self.master.pad_to(end);
        if end > self.span_frames {
            self.notes.push("Measurements include the rendered instrument/FX tail after the selected arrangement range.".into());
        }
        let tracks: Vec<_> = self
            .project
            .tracks
            .iter()
            .filter(|track| self.project.routing.is_empty() || observed.contains(&track.id))
            .map(|track| TrackAnalysis {
                track: track.id,
                name: track.name.clone(),
                metrics: self.tracks[&track.id].metrics(),
            })
            .chain(
                self.project
                    .routing
                    .buses
                    .iter()
                    .filter(|bus| observed.contains(&bus.id))
                    .map(|bus| TrackAnalysis {
                        track: bus.id,
                        name: format!("{} · Bus", bus.name),
                        metrics: self.tracks[&bus.id].metrics(),
                    }),
            )
            .collect();
        let master = self.master.metrics();
        let masking = if self.invalid {
            Vec::new()
        } else {
            measure_masking(&self.project, &self.tracks)
        };
        let suggestions = if self.invalid {
            self.notes.push("Analysis input was incomplete, out of order, outside the range or non-finite. Corrections were suppressed; analyze again.".into());
            Vec::new()
        } else {
            recommendations(
                &self.project,
                &self.settings,
                &tracks,
                &master,
                &self.tracks,
                &mut self.notes,
            )
        };
        if master.loudness_lufs.is_none() && self.rate == 48_000 {
            self.notes.push("LUFS needs a complete 400 ms block above the -70 LUFS gate; silence and shorter selections have no integrated loudness.".into());
        }
        MixReport {
            signature: project_signature(&self.project, &self.settings, self.rate),
            settings: self.settings,
            sample_rate: self.rate,
            tracks,
            master,
            masking,
            suggestions,
            notes: self.notes,
        }
    }
}

fn recommendations(
    project: &Project,
    settings: &MixSettings,
    analyses: &[TrackAnalysis],
    master: &MixMetrics,
    accumulators: &HashMap<Uuid, Accumulator>,
    notes: &mut Vec<String>,
) -> Vec<MixSuggestion> {
    let mut result = Vec::new();
    let in_scope = |track: &Track| {
        settings
            .selected_track
            .is_none_or(|selected| selected == track.id)
    };
    let runtime = crate::audio::external_drum_runtime_project(project);
    let any_solo = runtime.tracks.iter().any(|track| track.solo);
    // Measurements follow the rendered group state; proposals still edit the
    // original pad faders, locks and effect racks rather than composed values.
    let audible = |track: &Track| {
        runtime
            .find_track(track.id)
            .is_some_and(|track| !track.muted && (!any_solo || track.solo))
    };
    let mut track_gain = false;
    for analysis in analyses {
        let Some(track) = project.find_track(analysis.track) else {
            continue;
        };
        if !in_scope(track) || !audible(track) {
            continue;
        }
        if let Some(peak) = analysis
            .metrics
            .peak_db
            .filter(|peak| *peak > settings.target_peak_db + 0.5)
            && !MixLocks::for_track(track).gain
            && track.gain > 0.0
        {
            let reduction = (settings.target_peak_db - peak).max(-24.0);
            suggestion(
                &mut result,
                Some(track.id),
                "Leave track headroom",
                format!(
                    "{} reaches {:.1} dBFS sample peak. Reduce its fader by {:.1} dB toward {:.1} dBFS headroom. This preserves the existing FX settings; reanalyze after applying.",
                    track.name, peak, -reduction, settings.target_peak_db
                ),
                MixChange::Gain {
                    delta_db: reduction,
                },
            );
            track_gain = true;
        }
        if analysis
            .metrics
            .correlation
            .is_some_and(|value| value < -0.25)
        {
            notes.push(format!("{} has negative stereo correlation; check mono compatibility and source polarity by ear. Panning does not repair phase cancellation.", track.name));
        }
        let role = track_role(track);
        if !track.mix_locks.compression
            && !percussive(&role)
            // Post-pan energy cannot recover a discarded stereo channel. Keep
            // this input-threshold hypothesis to centered tracks; placement is
            // a separate optional correction applied after the appended FX.
            && track.pan.abs() < 0.01
            && !track.effects.iter().any(|effect| {
                effect.enabled
                    && matches!(
                        effect.settings,
                        EffectSettings::Compressor { .. } | EffectSettings::Limiter { .. }
                    )
            })
            && let Some(active) = analysis.metrics.active_rms_db
            && let Some(peak) = analysis.metrics.peak_db
            && peak > -24.0
            && active > -55.0
            && peak - active > 15.0
            && track.gain > 0.0
        {
            let fader_db = 20.0 * track.gain.log10();
            // Appended track FX precede the fader: translate measured output back
            // to their input scale, rather than applying a post-fader threshold.
            let threshold_db = (active + 6.0 - fader_db).clamp(-60.0, 0.0);
            suggestion(
                &mut result,
                Some(track.id),
                "Try gentle transient control",
                format!(
                    "{} has {:.1} dB between active RMS and sample peak. An optional 2:1 compressor, with no makeup gain, may stabilize sustained {}. Keep it only if the dynamics still feel right; threshold accounts for the current fader.",
                    track.name,
                    peak - active,
                    if role.is_empty() { "parts" } else { &role }
                ),
                MixChange::Compression {
                    threshold_db,
                    ratio: 2.0,
                    attack_ms: 25.0,
                    release_ms: 160.0,
                },
            );
        }
    }
    if settings.selected_track.is_none()
        && !track_gain
        && !project.master_mix_locks.gain
        && let Some(peak) = master
            .peak_db
            .filter(|peak| *peak > settings.target_peak_db + 0.5)
    {
        let delta_db = (settings.target_peak_db - peak).max(-24.0);
        suggestion(
            &mut result,
            None,
            "Leave output headroom",
            format!(
                "The master reaches {:.1} dBFS before output clamping. Add {:.1} dB attenuation after the existing master rack toward {:.1} dBFS. The input drive of current master FX is preserved.",
                peak, -delta_db, settings.target_peak_db
            ),
            MixChange::Gain { delta_db },
        );
    } else if track_gain
        && master
            .peak_db
            .is_some_and(|peak| peak > settings.target_peak_db + 0.5)
    {
        notes.push("Track headroom corrections are offered first. Reanalyze before adding a master trim, so the same excess level is not corrected twice.".into());
    }
    let mut equalized = HashSet::new();
    let mut panned = HashSet::new();
    for left_index in 0..analyses.len() {
        let left_analysis = &analyses[left_index];
        let Some(left) = project.find_track(left_analysis.track) else {
            continue;
        };
        if !audible(left) {
            continue;
        }
        for right_analysis in &analyses[left_index + 1..] {
            let Some(right) = project.find_track(right_analysis.track) else {
                continue;
            };
            if !audible(right) || (!in_scope(left) && !in_scope(right)) {
                continue;
            }
            let Some((band, windows, _)) =
                overlapping_band(&accumulators[&left.id], &accumulators[&right.id])
            else {
                continue;
            };
            let left_role = track_role(left);
            let right_role = track_role(right);
            let (cut, protected) = if priority(&left_role, band) >= priority(&right_role, band) {
                (right, left)
            } else {
                (left, right)
            };
            if in_scope(cut) && !cut.mix_locks.eq && equalized.insert(cut.id) {
                let frequency_hz = BAND_CENTRES[band]
                    .min(accumulators[&cut.id].rate as f32 * 0.40)
                    .max(20.0);
                suggestion(
                    &mut result,
                    Some(cut.id),
                    "Try a small masking cut",
                    format!(
                        "{} and {} share substantial {} energy in {} simultaneous 100 ms windows at comparable levels. Try -2 dB on {} while preserving {}'s role. This is possible masking, not proof of an audible problem; audition the pair.",
                        left.name, right.name, BAND_LABELS[band], windows, cut.name, protected.name
                    ),
                    MixChange::Eq {
                        frequency_hz,
                        gain_db: -2.0,
                        q: 0.8,
                    },
                );
            }
            if (2..=5).contains(&band)
                && !anchor_role(&left_role)
                && !anchor_role(&right_role)
                && left_analysis.metrics.stereo_width < 0.06
                && right_analysis.metrics.stereo_width < 0.06
                && left.pan.abs() < 0.05
                && right.pan.abs() < 0.05
                && !MixLocks::for_track(left).pan
                && !MixLocks::for_track(right).pan
                && !panned.contains(&left.id)
                && !panned.contains(&right.id)
            {
                for (track, pan) in [(left, -0.2), (right, 0.2)] {
                    if in_scope(track) {
                        panned.insert(track.id);
                        suggestion(
                            &mut result,
                            Some(track.id),
                            "Audition gentle stereo placement",
                            format!(
                                "{} and {} are narrow, centered parts with concurrent midrange overlap. A tentative {} placement may help separation. Musical intent is unknown: audition in stereo and mono and reject it if the balance worsens.",
                                left.name,
                                right.name,
                                if pan < 0.0 { "20% left" } else { "20% right" }
                            ),
                            MixChange::Pan { pan },
                        );
                    }
                }
            }
        }
    }
    result
}
fn suggestion(
    result: &mut Vec<MixSuggestion>,
    track: Option<Uuid>,
    title: &str,
    reason: String,
    change: MixChange,
) {
    result.push(MixSuggestion {
        id: result.len(),
        track,
        title: title.into(),
        reason,
        change,
    });
}
fn track_role(track: &Track) -> String {
    track
        .role
        .as_deref()
        .unwrap_or(&track.name)
        .to_ascii_lowercase()
}
fn percussive(role: &str) -> bool {
    [
        "drum",
        "kick",
        "snare",
        "hat",
        "cymbal",
        "percussion",
        "rhythm",
    ]
    .iter()
    .any(|word| role.contains(word))
}
fn anchor_role(role: &str) -> bool {
    percussive(role)
        || ["bass", "vocal", "voice", "lead", "humm"]
            .iter()
            .any(|word| role.contains(word))
}
fn priority(role: &str, band: usize) -> u8 {
    if (band <= 1 && (role.contains("bass") || role.contains("kick")))
        || ((2..=5).contains(&band)
            && (role.contains("vocal") || role.contains("voice") || role.contains("lead")))
    {
        3
    } else if band >= 6 && (role.contains("hat") || role.contains("cymbal")) {
        2
    } else {
        1
    }
}
fn measure_masking(
    project: &Project,
    accumulators: &HashMap<Uuid, Accumulator>,
) -> Vec<MaskingPair> {
    let runtime = crate::audio::external_drum_runtime_project(project);
    let any_solo = runtime.tracks.iter().any(|track| track.solo);
    let tracks: Vec<_> = if project.routing.is_empty() {
        runtime
            .tracks
            .iter()
            .filter(|track| !track.muted && (!any_solo || track.solo))
            .map(|track| track.id)
            .collect()
    } else {
        crate::audio::routed_stem_nodes(project).unwrap_or_default()
    };
    let mut pairs = Vec::new();
    for (index, left) in tracks.iter().enumerate() {
        for right in &tracks[index + 1..] {
            if let Some((band, windows, overlap)) =
                overlapping_band(&accumulators[left], &accumulators[right])
            {
                pairs.push(MaskingPair {
                    left: *left,
                    right: *right,
                    band,
                    windows,
                    overlap,
                });
            }
        }
    }
    pairs
}
fn overlapping_band(left: &Accumulator, right: &Accumulator) -> Option<(usize, usize, f32)> {
    let mut counts = [0_usize; 8];
    let mut scores = [0.0; 8];
    for (l, r) in left.windows.iter().zip(&right.windows) {
        if l.count == 0 || r.count == 0 {
            continue;
        }
        let lp = l.power / l.count as f64;
        let rp = r.power / r.count as f64;
        // A single transient, long silent gap or very quiet noise is not masking.
        if lp < 10_f64.powf(-65.0 / 10.0)
            || rp < 10_f64.powf(-65.0 / 10.0)
            || (10.0 * (lp / rp).log10()).abs() > 8.0
        {
            continue;
        }
        let ls: f64 = l.bands.iter().sum();
        let rs: f64 = r.bands.iter().sum();
        if ls <= 0.0 || rs <= 0.0 {
            continue;
        }
        let overlap: f64 = l
            .bands
            .iter()
            .zip(r.bands)
            .map(|(a, b)| (*a / ls).min(b / rs))
            .sum();
        if overlap < 0.55 {
            continue;
        }
        for band in 0..8 {
            let shared = (l.bands[band] / ls).min(r.bands[band] / rs);
            if shared > 0.12 {
                counts[band] += 1;
                scores[band] += shared;
            }
        }
    }
    (0..8)
        .filter(|band| counts[*band] >= 3)
        .max_by(|a, b| scores[*a].total_cmp(&scores[*b]))
        .map(|band| {
            (
                band,
                counts[band],
                (scores[band] / counts[band] as f64) as f32,
            )
        })
}

/// Cheap project-only fingerprint for immediate UI staleness. Derived cache and
/// waveform display data do not change the intended mix; disk metadata belongs
/// to input_signature and must also be rechecked before preview/apply.
fn audible_automation(lanes: &[crate::automation::AutomationLane]) -> Vec<impl Serialize + '_> {
    lanes.iter().filter(|lane| !lane.bypassed && !lane.points.is_empty()).map(|lane| {
        let points: Vec<_> = lane.points.iter()
            .map(|point| (point.beat, point.value, point.curve)).collect();
        (lane.target, points)
    }).collect()
}

pub fn project_signature(project: &Project, settings: &MixSettings, rate: u32) -> String {
    #[derive(Serialize)]
    enum Content<'a> {
        Audio(&'a str, f64),
        Midi(&'a [crate::model::Note]),
    }
    let tracks: Vec<_> = project
        .tracks
        .iter()
        .map(|track| {
            let clips: Vec<_> = track
                .clips
                .iter()
                .map(|clip| {
                    let content = match &clip.content {
                        ClipContent::Audio {
                            path,
                            source_duration_seconds,
                            ..
                        } => Content::Audio(path, *source_duration_seconds),
                        ClipContent::Midi { notes } => Content::Midi(notes),
                    };
                    (
                        clip.id,
                        &clip.name,
                        clip.start_beat,
                        clip.length_beats,
                        clip.source_offset_beats,
                        clip.locked,
                        clip.source_clip,
                        content,
                    )
                })
                .collect();
            (
                track.id,
                &track.name,
                track.kind,
                track.muted,
                track.solo,
                track.gain,
                track.pan,
                &track.role,
                &track.plugin,
                &track.native_instrument,
                (
                    &track.external_drum_rack,
                    &track.external_drum_pad,
                    track.midi_input_note,
                ),
                (&track.effects, audible_automation(&track.automation)),
                track.mix_locks,
                clips,
                track
                    .native_instrument
                    .as_ref()
                    .map(|native| native.render_version()),
            )
        })
        .collect();
    let bytes = serde_json::to_vec(&(
        ANALYSIS_VERSION,
        project.id,
        project.version,
        project.bpm,
        project.time_signature,
        &project.tempo_map,
        project.master_gain,
        (&project.master_effects, audible_automation(&project.master_automation)),
        project.master_mix_locks,
        &project.routing,
        settings,
        rate,
        tracks,
    ))
    .unwrap_or_default();
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hasher);
    format!("mix-v{ANALYSIS_VERSION}-{:016x}", hasher.finish())
}
pub fn input_signature(
    project: &Project,
    settings: &MixSettings,
    directory: &Path,
    rate: u32,
) -> String {
    let mut paths = BTreeSet::new();
    for track in &project.tracks {
        for clip in &track.clips {
            if let ClipContent::Audio { path, .. } = &clip.content {
                paths.insert(resolve(directory, path));
            }
        }
        if let Some(cache) = &track.render_cache {
            paths.insert(resolve(directory, &cache.path));
        }
        if let Some(plugin) = &track.plugin {
            paths.insert(resolve(directory, &plugin.path));
        }
    }
    for effect in project
        .tracks
        .iter()
        .flat_map(|track| &track.effects)
        .chain(project.routing.buses.iter().flat_map(|bus| &bus.effects))
        .chain(&project.master_effects)
    {
        if let EffectSettings::Vst3 { plugin } = &effect.settings {
            paths.insert(resolve(directory, &plugin.path));
        }
    }
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    project_signature(project, settings, rate).hash(&mut hasher);
    for track in &project.tracks {
        if let Some(cache) = &track.render_cache {
            // Freeze eligibility changes the rendered source even when its path
            // and metadata have not changed. UI project fingerprints omit this
            // derived state, while actionable disk fingerprints include it.
            serde_json::to_vec(&(track.id, cache))
                .unwrap_or_default()
                .hash(&mut hasher);
        }
    }
    for path in paths {
        path.hash(&mut hasher);
        match std::fs::metadata(&path) {
            Ok(metadata) => {
                metadata.len().hash(&mut hasher);
                metadata.is_file().hash(&mut hasher);
                metadata
                    .modified()
                    .ok()
                    .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                    .hash(&mut hasher);
            }
            Err(_) => "missing".hash(&mut hasher),
        }
    }
    format!("mix-input-v{ANALYSIS_VERSION}-{:016x}", hasher.finish())
}
fn resolve(directory: &Path, name: &str) -> PathBuf {
    let path = Path::new(name);
    if path.is_absolute() {
        path.to_owned()
    } else {
        directory.join(path)
    }
}

/// Apply an explicit selection to a cloned project. The app validates the
/// report's disk/input signature first and owns the single Undo checkpoint.
/// Locks and constraints are rechecked here; failure publishes no partial edit.
pub fn apply_selected(
    project: &Project,
    report: &MixReport,
    selected: &[usize],
) -> Result<Project, String> {
    project.validate()?;
    report.settings.validate()?;
    if selected.is_empty() {
        return Err("Select at least one mix suggestion".into());
    }
    let mut identifiers = HashSet::new();
    let mut components = HashSet::new();
    let mut changes = Vec::new();
    for id in selected {
        if !identifiers.insert(*id) {
            return Err("The same suggestion was selected more than once".into());
        }
        let suggestion = report
            .suggestions
            .iter()
            .find(|suggestion| suggestion.id == *id)
            .ok_or("A selected mix suggestion no longer exists")?;
        if report
            .suggestions
            .iter()
            .filter(|suggestion| suggestion.id == *id)
            .count()
            != 1
        {
            return Err("Mix suggestion identifiers are ambiguous".into());
        }
        let locks = match suggestion.track {
            Some(id) => {
                if report
                    .settings
                    .selected_track
                    .is_some_and(|selected| selected != id)
                {
                    return Err("Suggestion is outside the selected analysis track".into());
                }
                MixLocks::for_track(
                    project
                        .find_track(id)
                        .ok_or("The target mix track no longer exists")?,
                )
            }
            None => {
                if report.settings.selected_track.is_some() {
                    return Err("Master correction is outside selected-track analysis".into());
                }
                project.master_mix_locks
            }
        };
        if suggestion.change.locked(locks) {
            return Err(
                "A selected mixer control is protected by a lock or automation. Analyze again to review the available changes.".into(),
            );
        }
        let component = match suggestion.change {
            MixChange::Gain { .. } => 0,
            MixChange::Eq { .. } => 1,
            MixChange::Compression { .. } => 2,
            MixChange::Pan { .. } => 3,
        };
        if !components.insert((suggestion.track, component)) {
            return Err("Select only one correction for each mix component".into());
        }
        changes.push(suggestion);
    }
    // EQ first, dynamics second, and output trim last. A post-master gain must
    // never move ahead of nonlinear master processing or a new compressor.
    changes.sort_by_key(|suggestion| match suggestion.change {
        MixChange::Eq { .. } => 0,
        MixChange::Compression { .. } => 1,
        MixChange::Pan { .. } => 2,
        MixChange::Gain { .. } => 3,
    });
    let mut candidate = project.clone();
    for suggestion in changes {
        match &suggestion.change {
            MixChange::Gain { delta_db } => {
                if !delta_db.is_finite() || !(-24.0..=0.0).contains(delta_db) {
                    return Err(
                        "Mix gain correction must be a finite attenuation up to 24 dB".into(),
                    );
                }
                if let Some(id) = suggestion.track {
                    let track = candidate
                        .find_track_mut(id)
                        .ok_or("Mix track disappeared")?;
                    track.gain *= 10_f32.powf(*delta_db / 20.0);
                } else {
                    candidate
                        .master_effects
                        .push(new_effect(EffectSettings::Gain { gain_db: *delta_db }));
                }
            }
            MixChange::Pan { pan } => {
                if !pan.is_finite() || !(-0.35..=0.35).contains(pan) {
                    return Err("Mix pan correction must stay within 35% of center".into());
                }
                let id = suggestion
                    .track
                    .ok_or("A master pan correction is unsupported")?;
                candidate
                    .find_track_mut(id)
                    .ok_or("Mix track disappeared")?
                    .pan = *pan;
            }
            MixChange::Eq {
                frequency_hz,
                gain_db,
                q,
            } => {
                if !frequency_hz.is_finite()
                    || !(20.0..=20000.0).contains(frequency_hz)
                    || !gain_db.is_finite()
                    || !(-6.0..=0.0).contains(gain_db)
                    || !q.is_finite()
                    || !(0.3..=3.0).contains(q)
                {
                    return Err("Mix EQ correction is outside conservative bounds".into());
                }
                let mut bands = [EqBand {
                    enabled: false,
                    filter: EqFilter::Bell,
                    frequency_hz: 1000.0,
                    gain_db: 0.0,
                    q: 1.0,
                }; 8];
                bands[0] = EqBand {
                    enabled: true,
                    filter: EqFilter::Bell,
                    frequency_hz: *frequency_hz,
                    gain_db: *gain_db,
                    q: *q,
                };
                append(
                    &mut candidate,
                    suggestion.track,
                    new_effect(EffectSettings::Eq { bands }),
                )?;
            }
            MixChange::Compression {
                threshold_db,
                ratio,
                attack_ms,
                release_ms,
            } => {
                if !threshold_db.is_finite()
                    || !(-60.0..=0.0).contains(threshold_db)
                    || !ratio.is_finite()
                    || !(1.0..=3.0).contains(ratio)
                    || !attack_ms.is_finite()
                    || !(5.0..=100.0).contains(attack_ms)
                    || !release_ms.is_finite()
                    || !(50.0..=1000.0).contains(release_ms)
                {
                    return Err("Mix compression correction is outside conservative bounds".into());
                }
                append(
                    &mut candidate,
                    suggestion.track,
                    new_effect(EffectSettings::Compressor {
                        threshold_db: *threshold_db,
                        ratio: *ratio,
                        attack_ms: *attack_ms,
                        release_ms: *release_ms,
                        knee_db: 6.0,
                        makeup_db: 0.0,
                    }),
                )?;
            }
        }
    }
    candidate.validate()?;
    Ok(candidate)
}
fn new_effect(settings: EffectSettings) -> AudioEffect {
    let mut effect = AudioEffect::new(EffectKind::Gain);
    effect.settings = settings;
    effect
}
fn append(project: &mut Project, track: Option<Uuid>, effect: AudioEffect) -> Result<(), String> {
    match track {
        Some(id) => project
            .find_track_mut(id)
            .ok_or("Mix track disappeared")?
            .effects
            .push(effect),
        None => project.master_effects.push(effect),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::TrackKind;

    fn project() -> (Project, Uuid, Uuid) {
        let mut project = Project::new();
        let a = project.add_track(TrackKind::Audio);
        let b = project.add_track(TrackKind::Audio);
        project.find_track_mut(a).unwrap().name = "Guitar A".into();
        project.find_track_mut(b).unwrap().name = "Guitar B".into();
        (project, a, b)
    }
    fn settings(seconds: f64) -> MixSettings {
        MixSettings {
            length_beats: seconds * 2.0,
            ..MixSettings::default()
        }
    }
    fn sine(rate: u32, seconds: f64, hz: f64, amplitude: f32, right: f32) -> Vec<[f32; 2]> {
        (0..(seconds * rate as f64) as usize)
            .map(|index| {
                let sample = (std::f64::consts::TAU * hz * index as f64 / rate as f64).sin() as f32
                    * amplitude;
                [sample, sample * right]
            })
            .collect()
    }
    fn report(
        project: &Project,
        seconds: f64,
        a: Uuid,
        b: Uuid,
        left: &[[f32; 2]],
        right: &[[f32; 2]],
    ) -> MixReport {
        let mut analyzer = MixAnalyzer::new(project, &settings(seconds), 48_000).unwrap();
        analyzer.push(Some(a), 0, left);
        analyzer.push(Some(b), 0, right);
        let master: Vec<_> = left
            .iter()
            .zip(right)
            .map(|(a, b)| [a[0] + b[0], a[1] + b[1]])
            .collect();
        analyzer.push(None, 0, &master);
        analyzer.finish()
    }
    #[test]
    fn routed_bus_measurements_resolve_metadata_without_editing_an_upstream_child() {
        let (mut project, a, _) = project();
        let bus = crate::routing::add_bus(&mut project, "Guitar group").unwrap();
        crate::routing::set_track_output(
            &mut project,
            a,
            crate::routing::RoutingDestination::Bus(bus),
        )
        .unwrap();
        let frames = sine(48_000, 1.0, 400.0, 0.8, 1.0);
        let mut analyzer = MixAnalyzer::new(&project, &settings(1.0), 48_000).unwrap();
        analyzer.push(Some(bus), 0, &frames);
        analyzer.push(None, 0, &frames);
        let report = analyzer.finish();
        assert_eq!(report.tracks.len(), 1);
        assert_eq!(report.tracks[0].track, bus);
        assert!(report.tracks[0].name.contains("Guitar group"));
        assert!(report.tracks[0].metrics.peak_db.is_some());
        assert!(
            report
                .suggestions
                .iter()
                .all(|suggestion| suggestion.track.is_none())
        );
        assert!(
            !report
                .notes
                .iter()
                .any(|note| note.contains("Corrections were suppressed"))
        );
    }

    #[test]
    fn routing_controls_and_effect_module_metadata_invalidate_mix_evidence() {
        let (mut project, a, _) = project();
        let bus = crate::routing::add_bus(&mut project, "Stem bus").unwrap();
        crate::routing::set_track_output(
            &mut project,
            a,
            crate::routing::RoutingDestination::Bus(bus),
        )
        .unwrap();
        let options = settings(1.0);
        let signature = project_signature(&project, &options, 48_000);
        project.routing.find_bus_mut(bus).unwrap().gain = 0.7;
        assert_ne!(signature, project_signature(&project, &options, 48_000));
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("Fixture.vst3");
        std::fs::write(&path, b"first module").unwrap();
        project
            .routing
            .find_bus_mut(bus)
            .unwrap()
            .effects
            .push(AudioEffect::vst3(crate::model::PluginRef {
                path: path.to_string_lossy().into(),
                name: "Fixture".into(),
                class_id: "0123456789ABCDEF0123456789ABCDEF".into(),
                state: Vec::new(),
                parameters: Default::default(),
            }));
        let signature = input_signature(&project, &options, directory.path(), 48_000);
        std::fs::write(&path, b"changed module with different length").unwrap();
        assert_ne!(
            signature,
            input_signature(&project, &options, directory.path(), 48_000)
        );
    }
    #[test]
    fn silence_has_no_fabricated_levels_or_suggestions() {
        let (project, a, b) = project();
        let silent = vec![[0.0; 2]; 48_000];
        let report = report(&project, 1.0, a, b, &silent, &silent);
        assert_eq!(report.master, MixMetrics::default());
        assert!(
            report
                .tracks
                .iter()
                .all(|track| track.metrics == MixMetrics::default())
        );
        assert!(report.suggestions.is_empty());
    }
    #[test]
    fn known_tone_checks_rms_crest_and_bs1770_stereo_loudness() {
        let (project, a, b) = project();
        let tone = sine(48_000, 2.0, 997.0, 0.1, 1.0);
        let silence = vec![[0.0; 2]; tone.len()];
        let report = report(&project, 2.0, a, b, &tone, &silence);
        let metrics = &report.tracks[0].metrics;
        assert!((metrics.peak_db.unwrap() + 20.0).abs() < 0.01);
        assert!((metrics.rms_db.unwrap() + 23.0103).abs() < 0.01);
        assert!((metrics.crest_db.unwrap() - 3.0103).abs() < 0.01);
        assert!((metrics.loudness_lufs.unwrap() + 20.0).abs() < 0.08);
        assert!((metrics.correlation.unwrap() - 1.0).abs() < 1e-5);
        assert!(metrics.stereo_width < 1e-5);
        assert!((metrics.bands.iter().sum::<f32>() - 1.0).abs() < 1e-5);
    }
    #[test]
    fn opposite_polarity_keeps_spectral_energy_and_reports_mono_risk() {
        let (project, a, b) = project();
        let tone = sine(48_000, 1.0, 250.0, 0.1, -1.0);
        let silence = vec![[0.0; 2]; tone.len()];
        let report = report(&project, 1.0, a, b, &tone, &silence);
        let metrics = &report.tracks[0].metrics;
        assert!(metrics.rms_db.unwrap() > -24.0);
        assert!((metrics.correlation.unwrap() + 1.0).abs() < 1e-5);
        assert!((metrics.stereo_width - 1.0).abs() < 1e-5);
        assert!(metrics.bands.iter().any(|band| *band > 0.1));
        assert!(report.notes.iter().any(|note| note.contains("polarity")));
    }
    #[test]
    fn concurrent_energy_has_masking_and_pan_but_disjoint_parts_do_not() {
        let (project, a, b) = project();
        let tone = sine(48_000, 2.0, 780.0, 0.1, 1.0);
        let concurrent = report(&project, 2.0, a, b, &tone, &tone);
        assert!(
            concurrent
                .suggestions
                .iter()
                .any(|s| matches!(s.change, MixChange::Eq { .. }))
        );
        assert_eq!(
            concurrent
                .suggestions
                .iter()
                .filter(|s| matches!(s.change, MixChange::Pan { .. }))
                .count(),
            2
        );
        let mut first = tone.clone();
        let mut second = tone;
        first[48_000..].fill([0.0; 2]);
        second[..48_000].fill([0.0; 2]);
        let sequential = report(&project, 2.0, a, b, &first, &second);
        assert!(
            !sequential
                .suggestions
                .iter()
                .any(|s| matches!(s.change, MixChange::Eq { .. } | MixChange::Pan { .. }))
        );
        assert_eq!(concurrent.masking.len(), 1);
        assert!(concurrent.masking[0].overlap >= 0.12);
        assert!(sequential.masking.is_empty());
    }
    #[test]
    fn masking_diagnostic_is_independent_of_locked_suggestions_and_scope() {
        let (mut project, a, b) = project();
        let locks = MixLocks {
            gain: true,
            eq: true,
            compression: true,
            pan: true,
        };
        project.find_track_mut(a).unwrap().mix_locks = locks;
        project.find_track_mut(b).unwrap().mix_locks = locks;
        let tone = sine(48_000, 1.0, 780.0, 0.1, 1.0);
        let mut options = settings(1.0);
        options.selected_track = Some(a);
        let mut analyzer = MixAnalyzer::new(&project, &options, 48_000).unwrap();
        analyzer.push(Some(a), 0, &tone);
        analyzer.push(Some(b), 0, &tone);
        analyzer.push(None, 0, &tone);
        let measured = analyzer.finish();
        assert_eq!(measured.masking.len(), 1);
        assert!(measured.suggestions.is_empty());
        project.find_track_mut(b).unwrap().muted = true;
        let muted = report(&project, 1.0, a, b, &tone, &tone);
        assert!(muted.masking.is_empty());
    }
    #[test]
    fn legacy_soloed_drum_group_analyzes_pads_and_edits_their_original_faders() {
        use crate::external_drum_rack as rack;
        use crate::model::PluginRef;

        let mut project = Project::new();
        let source = project.add_track(TrackKind::Midi);
        let parent = project.find_track_mut(source).unwrap();
        parent.plugin = Some(PluginRef {
            path: "unused-MT.vst3".into(),
            class_id: rack::MT_CLASS_ID.into(),
            name: "MT-PowerDrumKit".into(),
            state: Vec::new(),
            parameters: Default::default(),
        });
        parent.gain = 0.5;
        parent.solo = true;
        rack::create(&mut project, source).unwrap();
        let a = rack::add_pad(&mut project, source, 36).unwrap();
        let b = rack::add_pad(&mut project, source, 38).unwrap();
        let plugin = project.find_track(source).unwrap().plugin.clone();
        project
            .find_track_mut(source)
            .unwrap()
            .external_drum_rack
            .as_mut()
            .unwrap()
            .shared_instance = false;
        project.find_track_mut(a).unwrap().plugin = plugin.clone();
        project.find_track_mut(b).unwrap().plugin = plugin;
        project.find_track_mut(a).unwrap().gain = 0.8;
        project.find_track_mut(b).unwrap().mix_locks.gain = true;
        let original = serde_json::to_vec(&project).unwrap();
        let tone = sine(48_000, 1.0, 780.0, 0.9, 1.0);
        let measured = report(&project, 1.0, a, b, &tone, &tone);

        assert_eq!(measured.masking.len(), 1);
        assert_eq!(
            (measured.masking[0].left, measured.masking[0].right),
            (a, b)
        );
        assert!(
            measured
                .suggestions
                .iter()
                .all(|suggestion| { suggestion.track == Some(a) || suggestion.track == Some(b) })
        );
        let gain = measured
            .suggestions
            .iter()
            .find(|suggestion| {
                suggestion.track == Some(a) && matches!(suggestion.change, MixChange::Gain { .. })
            })
            .expect("A soloed group's audible pad needs a headroom correction");
        assert!(!measured.suggestions.iter().any(|suggestion| {
            suggestion.track == Some(b) && matches!(suggestion.change, MixChange::Gain { .. })
        }));
        let MixChange::Gain { delta_db } = gain.change else {
            unreachable!()
        };
        let candidate = apply_selected(&project, &measured, &[gain.id]).unwrap();
        let expected = 0.8 * 10.0_f32.powf(delta_db / 20.0);
        assert!((candidate.find_track(a).unwrap().gain - expected).abs() < 1e-6);
        assert_eq!(candidate.find_track(source).unwrap().gain, 0.5);
        assert_eq!(serde_json::to_vec(&project).unwrap(), original);

        project.find_track_mut(source).unwrap().muted = true;
        let muted = report(&project, 1.0, a, b, &tone, &tone);
        assert!(muted.masking.is_empty());
        assert!(
            muted
                .suggestions
                .iter()
                .all(|suggestion| suggestion.track.is_none())
        );
    }
    #[test]
    fn shared_drum_mix_analysis_targets_the_kit_bus_and_preserves_midi_lanes() {
        use crate::external_drum_rack as rack;
        let mut project = Project::new();
        let source = project.add_track(TrackKind::Midi);
        project.find_track_mut(source).unwrap().plugin = Some(crate::model::PluginRef {
            path: "MT.vst3".into(),
            class_id: rack::MT_CLASS_ID.into(),
            name: "MT-PowerDrumKit".into(),
            state: vec![],
            parameters: Default::default(),
        });
        rack::create(&mut project, source).unwrap();
        let other = project.add_track(TrackKind::Midi);
        let tone = sine(48_000, 1.0, 780.0, 0.9, 1.0);
        let measured = report(&project, 1.0, source, other, &tone, &tone);
        assert_eq!(measured.masking.len(), 1);
        assert!(measured.suggestions.iter().all(|suggestion| {
            suggestion
                .track
                .is_none_or(|id| id == source || id == other)
        }));
        let gain = measured
            .suggestions
            .iter()
            .find(|suggestion| {
                suggestion.track == Some(source)
                    && matches!(suggestion.change, MixChange::Gain { .. })
            })
            .unwrap();
        let candidate = apply_selected(&project, &measured, &[gain.id]).unwrap();
        assert!(
            candidate.find_track(source).unwrap().gain < project.find_track(source).unwrap().gain
        );
        for track in project
            .tracks
            .iter()
            .filter(|track| track.external_drum_pad.is_some())
        {
            assert_eq!(
                serde_json::to_vec(candidate.find_track(track.id).unwrap()).unwrap(),
                serde_json::to_vec(track).unwrap()
            );
        }
    }

    #[test]
    fn drum_rack_routing_changes_invalidate_mix_and_auto_mix_reports() {
        use crate::external_drum_rack as rack;
        use crate::model::PluginRef;

        let mut project = Project::new();
        let source = project.add_track(TrackKind::Midi);
        project.find_track_mut(source).unwrap().plugin = Some(PluginRef {
            path: "unused-MT.vst3".into(),
            class_id: rack::MT_CLASS_ID.into(),
            name: "MT-PowerDrumKit".into(),
            state: Vec::new(),
            parameters: Default::default(),
        });
        rack::create(&mut project, source).unwrap();
        let child = rack::add_pad(&mut project, source, 36).unwrap();
        let settings = settings(1.0);
        let original = project_signature(&project, &settings, 48_000);
        let auto_mix = crate::auto_mix::project_signature(&project);
        let master = crate::master_assistant::project_signature(&project);

        let mut changed = project.clone();
        changed
            .find_track_mut(source)
            .unwrap()
            .external_drum_rack
            .as_mut()
            .unwrap()
            .enabled = false;
        assert_ne!(project_signature(&changed, &settings, 48_000), original);
        assert_ne!(crate::auto_mix::project_signature(&changed), auto_mix);
        assert_ne!(crate::master_assistant::project_signature(&changed), master);

        let mut changed = project.clone();
        changed
            .find_track_mut(source)
            .unwrap()
            .external_drum_rack
            .as_mut()
            .unwrap()
            .bindings[0]
            .output_note = 38;
        assert_ne!(project_signature(&changed, &settings, 48_000), original);

        let mut changed = project.clone();
        changed.find_track_mut(child).unwrap().midi_input_note = Some(38);
        assert_ne!(project_signature(&changed, &settings, 48_000), original);

        let mut changed = project;
        changed.find_track_mut(child).unwrap().external_drum_pad = None;
        assert_ne!(project_signature(&changed, &settings, 48_000), original);
    }
    #[test]
    fn bass_role_is_protected_and_quiet_noise_is_not_masking() {
        let (mut project, a, b) = project();
        project.find_track_mut(a).unwrap().role = Some("bass".into());
        let tone = sine(48_000, 1.0, 125.0, 0.1, 1.0);
        let concurrent = report(&project, 1.0, a, b, &tone, &tone);
        assert!(
            concurrent
                .suggestions
                .iter()
                .any(|s| s.track == Some(b) && matches!(s.change, MixChange::Eq { .. }))
        );
        assert!(!concurrent.suggestions.iter().any(|s| s.track == Some(a)
            && matches!(s.change, MixChange::Eq { .. } | MixChange::Pan { .. })));
        let noise = sine(48_000, 1.0, 125.0, 0.00001, 1.0);
        let quiet = report(&project, 1.0, a, b, &tone, &noise);
        assert!(
            !quiet
                .suggestions
                .iter()
                .any(|s| matches!(s.change, MixChange::Eq { .. }))
        );
    }
    #[test]
    fn integrated_gate_excludes_long_silence_and_quiet_passages() {
        let (project, a, b) = project();
        let mut tone = sine(48_000, 1.0, 997.0, 0.1, 1.0);
        tone.extend(vec![[0.0; 2]; 96_000]);
        let silence = vec![[0.0; 2]; tone.len()];
        let report = report(&project, 3.0, a, b, &tone, &silence);
        assert!((report.master.loudness_lufs.unwrap() + 20.0).abs() < 1.0);
        assert!(report.master.rms_db.unwrap() < -27.0);
    }
    #[test]
    fn chunking_is_invariant_and_other_rates_do_not_fake_lufs() {
        let (project, a, _) = project();
        let tone = sine(48_000, 1.0, 997.0, 0.1, 1.0);
        let mut whole = MixAnalyzer::new(&project, &settings(1.0), 48_000).unwrap();
        whole.push(Some(a), 0, &tone);
        let expected = whole.finish().tracks[0].metrics.clone();
        let mut chunks = MixAnalyzer::new(&project, &settings(1.0), 48_000).unwrap();
        for (index, chunk) in tone.chunks(137).enumerate() {
            chunks.push(Some(a), (index * 137) as u64, chunk);
        }
        assert_eq!(chunks.finish().tracks[0].metrics, expected);
        let mut other = MixAnalyzer::new(&project, &settings(1.0), 44_100).unwrap();
        other.push(Some(a), 0, &sine(44_100, 1.0, 997.0, 0.1, 1.0));
        let other = other.finish();
        assert!((other.tracks[0].metrics.rms_db.unwrap() + 23.0103).abs() < 0.01);
        assert!(other.tracks[0].metrics.loudness_lufs.is_none());
    }
    #[test]
    fn invalid_streams_and_ranges_never_offer_corrections() {
        let (project, a, _) = project();
        let mut analyzer = MixAnalyzer::new(&project, &settings(1.0), 48_000).unwrap();
        analyzer.push(Some(a), 0, &[[1.2; 2]; 256]);
        analyzer.push(Some(a), 0, &[[1.2; 2]; 256]);
        analyzer.push(None, 256, &[[f32::NAN; 2]]);
        assert!(analyzer.finish().suggestions.is_empty());
        assert!(MixAnalyzer::new(&project, &settings(121.0), 48_000).is_err());
        assert!(
            MixSettings {
                start_beat: f64::NAN,
                ..MixSettings::default()
            }
            .validate()
            .is_err()
        );
    }
    fn manual_report(project: &Project, track: Option<Uuid>, change: MixChange) -> MixReport {
        MixReport {
            signature: project_signature(project, &MixSettings::default(), 48_000),
            settings: MixSettings::default(),
            sample_rate: 48_000,
            tracks: Vec::new(),
            master: MixMetrics::default(),
            masking: Vec::new(),
            suggestions: vec![MixSuggestion {
                id: 0,
                track,
                title: "Test".into(),
                reason: "Measured".into(),
                change,
            }],
            notes: Vec::new(),
        }
    }
    #[test]
    fn apply_rechecks_locks_and_preserves_existing_effects_sources_and_ids() {
        let (mut project, a, _) = project();
        project
            .find_track_mut(a)
            .unwrap()
            .effects
            .push(AudioEffect::new(EffectKind::Saturation));
        let original = serde_json::to_value(&project).unwrap();
        let report = manual_report(
            &project,
            Some(a),
            MixChange::Eq {
                frequency_hz: 315.0,
                gain_db: -2.0,
                q: 0.8,
            },
        );
        let candidate = apply_selected(&project, &report, &[0]).unwrap();
        assert_eq!(
            candidate.find_track(a).unwrap().effects[..1],
            project.find_track(a).unwrap().effects
        );
        assert_eq!(
            candidate.find_track(a).unwrap().clips.len(),
            project.find_track(a).unwrap().clips.len()
        );
        assert_eq!(candidate.find_track(a).unwrap().id, a);
        assert_eq!(serde_json::to_value(&project).unwrap(), original);
        project.find_track_mut(a).unwrap().mix_locks.eq = true;
        assert!(apply_selected(&project, &report, &[0]).is_err());
        assert!(apply_selected(&project, &report, &[99]).is_err());
        assert!(apply_selected(&project, &report, &[0, 0]).is_err());
    }

    #[test]
    fn mix_changes_respect_active_gain_and_pan_automation() {
        use crate::automation::{AutomationCurve, AutomationLane, AutomationTarget};

        let (mut project, a, b) = project();
        let tone = sine(48_000, 1.0, 780.0, 0.8, 1.0);
        let initial = report(&project, 1.0, a, b, &tone, &tone);
        let fader_changes: Vec<_> = initial.suggestions.iter()
            .filter(|suggestion| suggestion.track == Some(a)
                && matches!(suggestion.change, MixChange::Gain { .. } | MixChange::Pan { .. }))
            .map(|suggestion| suggestion.id)
            .collect();
        assert_eq!(fader_changes.len(), 2);

        let track = project.find_track_mut(a).unwrap();
        for target in [AutomationTarget::Volume, AutomationTarget::Pan] {
            let mut lane = AutomationLane::new(target);
            lane.insert_or_update_point(0.0, 0.9, AutomationCurve::Linear, None);
            track.automation.push(lane);
        }
        for id in &fader_changes {
            assert!(apply_selected(&project, &initial, &[*id]).is_err());
        }
        let protected = report(&project, 1.0, a, b, &tone, &tone);
        assert!(!protected.suggestions.iter().any(|suggestion| suggestion.track == Some(a)
            && matches!(suggestion.change, MixChange::Gain { .. } | MixChange::Pan { .. })));

        for lane in &mut project.find_track_mut(a).unwrap().automation {
            lane.bypassed = true;
        }
        let candidate = apply_selected(&project, &initial, &fader_changes).unwrap();
        let track = candidate.find_track(a).unwrap();
        assert!(track.pan < 0.0 && track.gain < 1.0);
        assert_eq!(track.automation, project.find_track(a).unwrap().automation);
    }
    #[test]
    fn master_trim_is_after_existing_non_linear_effects_and_capacity_is_atomic() {
        let (mut project, _, _) = project();
        project
            .master_effects
            .push(AudioEffect::new(EffectKind::Saturation));
        let report = manual_report(&project, None, MixChange::Gain { delta_db: -6.0 });
        let candidate = apply_selected(&project, &report, &[0]).unwrap();
        assert_eq!(candidate.master_gain, project.master_gain);
        assert_eq!(candidate.master_effects[0], project.master_effects[0]);
        assert_eq!(
            candidate.master_effects[1].settings,
            EffectSettings::Gain { gain_db: -6.0 }
        );
        project.master_effects = (0..crate::effects::MAX_EFFECTS)
            .map(|_| AudioEffect::new(EffectKind::Gain))
            .collect();
        let before = serde_json::to_vec(&project).unwrap();
        assert!(apply_selected(&project, &report, &[0]).is_err());
        assert_eq!(serde_json::to_vec(&project).unwrap(), before);
    }
    #[test]
    fn signatures_follow_mixer_locks_tempo_native_versions_and_file_metadata() {
        let (mut project, a, _) = project();
        let settings = MixSettings::default();
        let original = project_signature(&project, &settings, 48_000);
        project.find_track_mut(a).unwrap().gain = 0.5;
        assert_ne!(project_signature(&project, &settings, 48_000), original);
        let gain = project_signature(&project, &settings, 48_000);
        project.find_track_mut(a).unwrap().mix_locks.eq = true;
        assert_ne!(project_signature(&project, &settings, 48_000), gain);
        let locked = project_signature(&project, &settings, 48_000);
        project.bpm = 100.0;
        assert_ne!(project_signature(&project, &settings, 48_000), locked);
        assert_ne!(
            project_signature(&project, &settings, 44_100),
            project_signature(&project, &settings, 48_000)
        );
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("take.wav");
        project
            .find_track_mut(a)
            .unwrap()
            .clips
            .push(audio_clip("take.wav"));
        let absent = input_signature(&project, &settings, directory.path(), 48_000);
        std::fs::write(&path, [1, 2, 3]).unwrap();
        let present = input_signature(&project, &settings, directory.path(), 48_000);
        assert_ne!(absent, present);
        std::fs::write(&path, [1, 2, 3, 4]).unwrap();
        assert_ne!(
            present,
            input_signature(&project, &settings, directory.path(), 48_000)
        );
        let intended = project_signature(&project, &settings, 48_000);
        project.find_track_mut(a).unwrap().render_cache = Some(crate::model::TrackRenderCache {
            path: "take.wav".into(),
            signature: "render-1".into(),
            length_beats: 1.0,
            storage: crate::cache::CacheStorage::Persistent,
        });
        assert_eq!(intended, project_signature(&project, &settings, 48_000));
        let cached = input_signature(&project, &settings, directory.path(), 48_000);
        project
            .find_track_mut(a)
            .unwrap()
            .render_cache
            .as_mut()
            .unwrap()
            .signature = "render-2".into();
        assert_ne!(
            cached,
            input_signature(&project, &settings, directory.path(), 48_000)
        );
        let midi = project.add_track(TrackKind::Midi);
        let plain = project_signature(&project, &settings, 48_000);
        project.find_track_mut(midi).unwrap().native_instrument =
            Some(crate::synth::NativeInstrument::Synth(Default::default()));
        assert_ne!(plain, project_signature(&project, &settings, 48_000));
    }
    #[test]
    fn analysis_signatures_track_only_audible_automation_changes() {
        use crate::automation::{AutomationCurve, AutomationLane, AutomationTarget};
        let mut project = Project::new();
        let id = project.add_track(crate::model::TrackKind::Audio);
        let signature = |p: &Project| project_signature(p, &MixSettings::default(), 48_000);
        let original = signature(&project);
        let mut lane = AutomationLane::new(AutomationTarget::Volume);
        lane.insert_or_update_point(0.0, 0.0, AutomationCurve::Step, None);
        project.find_track_mut(id).unwrap().automation.push(lane.clone());
        let muted = signature(&project);
        assert_ne!(muted, original);
        project.tracks[0].automation[0].visible ^= true;
        assert_eq!(muted, signature(&project));
        project.tracks[0].automation[0].bypassed = true;
        assert_eq!(original, signature(&project));
        project.master_automation.push(lane);
        assert_ne!(original, signature(&project));
    }

    fn audio_clip(path: &str) -> crate::model::Clip {
        crate::model::Clip {
            id: Uuid::new_v4(),
            name: "Immutable take".into(),
            start_beat: 0.0,
            length_beats: 1.0,
            source_offset_beats: 0.25,
            locked: true,
            source_clip: None,
            audio_edit: Default::default(),
            warp_source: None,
            midi_controls: Vec::new(),
            content: ClipContent::Audio {
                path: path.into(),
                peaks: vec![0.2, 0.4],
                source_duration_seconds: 1.0,
            },
        }
    }
    #[test]
    fn applying_real_audio_source_preserves_bytes_and_round_trips_locks() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("take.wav");
        let mut writer = hound::WavWriter::create(
            &path,
            hound::WavSpec {
                channels: 2,
                sample_rate: 48_000,
                bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float,
            },
        )
        .unwrap();
        for frame in sine(48_000, 0.01, 997.0, 0.1, 1.0) {
            for sample in frame {
                writer.write_sample(sample).unwrap();
            }
        }
        writer.finalize().unwrap();
        let source_bytes = std::fs::read(&path).unwrap();
        let (mut project, a, _) = project();
        project
            .find_track_mut(a)
            .unwrap()
            .clips
            .push(audio_clip(path.to_str().unwrap()));
        project.find_track_mut(a).unwrap().mix_locks.pan = true;
        let report = manual_report(&project, Some(a), MixChange::Gain { delta_db: -3.0 });
        let candidate = apply_selected(&project, &report, &[0]).unwrap();
        assert_eq!(
            serde_json::to_value(&candidate.find_track(a).unwrap().clips).unwrap(),
            serde_json::to_value(&project.find_track(a).unwrap().clips).unwrap()
        );
        assert_eq!(std::fs::read(&path).unwrap(), source_bytes);
        let saved = directory.path().join("mix.noctave.json");
        candidate.save(&saved).unwrap();
        let loaded = Project::load(&saved).unwrap();
        assert_eq!(
            loaded.find_track(a).unwrap().mix_locks,
            candidate.find_track(a).unwrap().mix_locks
        );
        assert_eq!(
            loaded.find_track(a).unwrap().gain,
            candidate.find_track(a).unwrap().gain
        );
        assert_eq!(std::fs::read(&path).unwrap(), source_bytes);
    }
    #[test]
    fn headroom_does_not_offer_duplicate_track_and_master_attenuation() {
        let (mut project, a, b) = project();
        let tone = sine(48_000, 1.0, 997.0, 0.6, 1.0);
        let first = report(&project, 1.0, a, b, &tone, &tone);
        assert!(first.master.peak_db.unwrap() > 0.0);
        assert_eq!(
            first
                .suggestions
                .iter()
                .filter(|s| matches!(s.change, MixChange::Gain { .. }))
                .count(),
            2
        );
        assert!(!first.suggestions.iter().any(|s| s.track.is_none()));
        project.find_track_mut(a).unwrap().mix_locks.gain = true;
        project.find_track_mut(b).unwrap().mix_locks.gain = true;
        let locked_tracks = report(&project, 1.0, a, b, &tone, &tone);
        assert!(
            locked_tracks
                .suggestions
                .iter()
                .any(|s| s.track.is_none() && matches!(s.change, MixChange::Gain { .. }))
        );
        project.master_mix_locks.gain = true;
        let all_locked = report(&project, 1.0, a, b, &tone, &tone);
        assert!(
            !all_locked
                .suggestions
                .iter()
                .any(|s| matches!(s.change, MixChange::Gain { .. }))
        );
    }
    #[test]
    fn compression_uses_active_energy_role_and_pre_fader_input_scale() {
        let (mut project, a, b) = project();
        let mut tone = sine(48_000, 1.0, 997.0, 0.02, 1.0);
        tone[100..108].fill([0.9; 2]);
        let silence = vec![[0.0; 2]; tone.len()];
        project.find_track_mut(a).unwrap().gain = 0.1;
        project.find_track_mut(a).unwrap().role = Some("vocal".into());
        let measured = report(&project, 1.0, a, b, &tone, &silence);
        let threshold = measured
            .suggestions
            .iter()
            .find_map(|s| match s.change {
                MixChange::Compression { threshold_db, .. } => Some(threshold_db),
                _ => None,
            })
            .unwrap();
        let active = measured.tracks[0].metrics.active_rms_db.unwrap();
        assert!((threshold - (active + 6.0 + 20.0)).abs() < 0.01);
        project.find_track_mut(a).unwrap().role = Some("drums".into());
        let drums = report(&project, 1.0, a, b, &tone, &silence);
        assert!(
            !drums
                .suggestions
                .iter()
                .any(|s| matches!(s.change, MixChange::Compression { .. }))
        );
    }
    #[test]
    fn tails_are_counted_only_when_observed_and_unobserved_padding_is_bounded() {
        let (project, a, _) = project();
        let mut analyzer = MixAnalyzer::new(&project, &settings(1.0), 48_000).unwrap();
        let tone = sine(48_000, 2.0, 997.0, 0.1, 1.0);
        analyzer.push(Some(a), 0, &tone);
        analyzer.push(None, 0, &tone);
        let finished = analyzer.finish();
        assert!((finished.master.rms_db.unwrap() + 23.0103).abs() < 0.01);
        assert!(finished.notes.iter().any(|note| note.contains("tail")));
        let mut silent = Accumulator::new(384_000);
        silent.pad_to(384_000 * 150);
        assert_eq!(silent.windows.len(), 1500);
        assert_eq!(
            silent.windows.iter().map(|w| w.count).sum::<u64>(),
            384_000 * 150
        );
        assert_eq!(silent.metrics(), MixMetrics::default());
    }
    #[test]
    fn fractional_range_uses_the_renderer_absolute_sample_boundaries() {
        let (project, a, b) = project();
        // The fractional start/end each lie just beyond an integer sample.
        // ceil(duration) is 48001, while ceil(end)-ceil(start) is 48000.
        let options = MixSettings {
            start_beat: 0.4 / 48_000.0 * 2.0,
            length_beats: (48_000.1 / 48_000.0) * 2.0,
            ..MixSettings::default()
        };
        let mut analyzer = MixAnalyzer::new(&project, &options, 48_000).unwrap();
        assert_eq!(analyzer.span_frames, 48_000);
        let tone = sine(48_000, 1.0, 780.0, 0.1, 1.0);
        analyzer.push(Some(a), 0, &tone);
        analyzer.push(Some(b), 0, &tone);
        analyzer.push(None, 0, &tone);
        let measured = analyzer.finish();
        assert_eq!(measured.masking.len(), 1);
        assert!(
            !measured
                .notes
                .iter()
                .any(|note| note.contains("Corrections were suppressed"))
        );
    }

    #[test]
    fn clip_reference_reads_only_selected_source_frames() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sections.wav");
        let spec = hound::WavSpec { channels: 2, sample_rate: 8000, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
        let mut writer = hound::WavWriter::create(&path, spec).unwrap();
        for i in 0..16000 {
            let sample: i16 = if i < 8000 { 0 } else if i % 4 < 2 { 12000 } else { -12000 };
            writer.write_sample(sample).unwrap();
            writer.write_sample(-sample).unwrap();
        }
        writer.finalize().unwrap();
        let selected = analyze_reference_clip(&path, "Chorus".into(), 1.0, 0.5).unwrap();
        assert_eq!(selected.duration_seconds, 0.5);
        let wave = crate::model::load_wave_window(&path, Some((1.0, 0.5))).unwrap();
        assert_eq!(wave.samples.len(), 4000);
        assert!(wave.samples.iter().all(|s| s[0].abs() > 0.3 && s[0] == -s[1]));
    }

    #[test]
    fn reference_track_loader_computes_lufs_spectrum_crest_width_and_eq_deltas() {
        let dir = tempfile::tempdir().unwrap();
        let ref_wav = dir.path().join("ref_44k.wav");
        // Write 1.2s stereo 44.1 kHz WAV with mid/side separation & high-shelf brightness (3 kHz + 400 Hz).
        let rate = 44_100_u32;
        let mut writer = hound::WavWriter::create(
            &ref_wav,
            hound::WavSpec {
                channels: 2,
                sample_rate: rate,
                bits_per_sample: 24,
                sample_format: hound::SampleFormat::Int,
            },
        )
        .unwrap();
        let scale = (1_u64 << 23) as f32;
        for i in 0..(rate as usize * 6 / 5) {
            let t = i as f32 / rate as f32;
            let body = (std::f32::consts::TAU * 420.0 * t).sin() * 0.25;
            let air = (std::f32::consts::TAU * 4200.0 * t).sin() * 0.30;
            let left = (body + air).clamp(-0.98, 0.98);
            let right = (body - air).clamp(-0.98, 0.98);
            writer.write_sample((left * scale) as i32).unwrap();
            writer.write_sample((right * scale) as i32).unwrap();
        }
        writer.finalize().unwrap();

        let profile = analyze_reference_file(&ref_wav).unwrap();
        assert_eq!(profile.name, "ref_44k.wav");
        assert_eq!(profile.source_sample_rate, 44_100);
        assert!((profile.duration_seconds - 1.2).abs() < 0.01);
        assert!(profile.metrics.loudness_lufs.is_some());
        assert!(profile.estimated_true_peak_db.is_some());
        assert!(profile.metrics.crest_db.is_some_and(|c| c > 0.0));
        assert!(profile.metrics.stereo_width > 0.25);
        let sum_bands: f32 = profile.metrics.bands.iter().sum();
        assert!((sum_bands - 1.0).abs() < 0.01);
        // Dominant energy resides around 200-500 Hz (band 2) and 3-6 kHz (band 5).
        assert!(profile.metrics.bands[5] > 0.2);

        // Error handling for bad extension / missing file
        let bad_ext = dir.path().join("bad.xyz");
        std::fs::write(&bad_ext, b"1234").unwrap();
        assert!(analyze_reference_file(&bad_ext).is_err());
        assert!(analyze_reference_file(dir.path().join("missing.wav")).is_err());

        // EQ deltas scale with match_strength and respect cuts-only vs allow_boost.
        let mut muddy_mix = profile.metrics.clone();
        muddy_mix.bands = [0.45, 0.30, 0.15, 0.05, 0.02, 0.01, 0.01, 0.01];
        assert!(compute_reference_eq_bands(&muddy_mix, &profile.metrics, 0.0, true).is_empty());
        let half = compute_reference_eq_bands(&muddy_mix, &profile.metrics, 0.5, true);
        let full = compute_reference_eq_bands(&muddy_mix, &profile.metrics, 1.0, true);
        assert!(!half.is_empty());
        assert!(full[0].3.abs() >= half[0].3.abs());
        let cuts_only = compute_reference_eq_bands(&muddy_mix, &profile.metrics, 1.0, false);
        assert!(!cuts_only.is_empty());
        assert!(cuts_only.iter().all(|(_, _, f, g, _)| *f == EqFilter::Bell && *g <= 0.0));
    }
}
