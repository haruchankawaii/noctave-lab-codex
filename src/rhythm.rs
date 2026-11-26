//! Calibrated acoustic rhythm evidence and conservative, source-linked drum alternatives.
//! Templates describe the user's sounds. No words or universal drum model are inferred.
use crate::model::{Clip, ClipContent, Note, Project, Track, TrackKind, WaveData};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use uuid::Uuid;

pub const DETECTOR_VERSION: u32 = 2;
const EPS: f64 = 1e-7;
const MAX_HITS: usize = 8192;
const MAX_SECONDS: f64 = 120.0;
const FEATURE_RATE: usize = 12_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DrumClass {
    Kick,
    Snare,
    Hat,
    #[default]
    Unknown,
}
impl DrumClass {
    pub const ALL: &'static [Self] = &[Self::Kick, Self::Snare, Self::Hat];
    pub fn name(self) -> &'static str {
        match self {
            Self::Kick => "Kick",
            Self::Snare => "Snare",
            Self::Hat => "Hat",
            Self::Unknown => "Unknown",
        }
    }
}
/// Normalized spectral and envelope measurements of an actual transient.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DrumFeature {
    pub low_energy: f32,
    pub mid_energy: f32,
    pub high_energy: f32,
    pub centroid: f32,
    pub zero_crossing: f32,
    pub attack: f32,
    pub decay: f32,
    pub transient: f32,
}
impl DrumFeature {
    fn values(&self) -> [f32; 8] {
        [
            self.low_energy,
            self.mid_energy,
            self.high_energy,
            self.centroid,
            self.zero_crossing,
            self.attack,
            self.decay,
            self.transient,
        ]
    }
    fn from_values(v: [f32; 8]) -> Self {
        Self {
            low_energy: v[0],
            mid_energy: v[1],
            high_energy: v[2],
            centroid: v[3],
            zero_crossing: v[4],
            attack: v[5],
            decay: v[6],
            transient: v[7],
        }
    }
    fn validate(&self) -> Result<(), String> {
        if self
            .values()
            .iter()
            .any(|v| !v.is_finite() || !(0.0..=1.0).contains(v))
        {
            return Err("Invalid normalized drum feature".into());
        }
        Ok(())
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DrumTemplate {
    /// Missing provenance belongs to the original detector. Keep it saveable,
    /// but do not compare its features to a changed preprocessing pipeline.
    #[serde(default = "legacy_detector_version")]
    pub detector_version: u32,
    pub class: DrumClass,
    pub sample_count: usize,
    pub mean: DrumFeature,
    pub spread: DrumFeature,
    pub source_fingerprint: String,
    pub duration_seconds: f64,
}
fn legacy_detector_version() -> u32 {
    1
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DrumCalibration {
    #[serde(default)]
    pub templates: Vec<DrumTemplate>,
}
impl DrumCalibration {
    pub fn has(&self, class: DrumClass) -> bool {
        self.templates
            .iter()
            .any(|t| t.class == class && t.detector_version == DETECTOR_VERSION)
    }
    pub fn signature(&self) -> String {
        fingerprint(
            "calibration-v2",
            &serde_json::to_vec(self).unwrap_or_default(),
        )
    }
    pub fn validate(&self) -> Result<(), String> {
        if self.templates.len() > 3 {
            return Err("Drum calibration contains more than three classes".into());
        }
        for (i, t) in self.templates.iter().enumerate() {
            t.mean.validate()?;
            t.spread.validate()?;
            if t.detector_version == 0
                || t.detector_version > DETECTOR_VERSION
                || t.class == DrumClass::Unknown
                || !(4..=128).contains(&t.sample_count)
                || t.source_fingerprint.is_empty()
                || t.source_fingerprint.len() > 128
                || !t.duration_seconds.is_finite()
                || !(0.01..=MAX_SECONDS).contains(&t.duration_seconds)
                || self.templates[..i].iter().any(|p| p.class == t.class)
            {
                return Err("Invalid or duplicate calibrated drum template".into());
            }
            if self.templates[..i].iter().any(|p| {
                p.detector_version == t.detector_version
                    && feature_distance(&p.mean, &t.mean) < 0.12
            }) {
                return Err(
                    "Calibrated drum classes sound too similar. Record more distinct examples"
                        .into(),
                );
            }
        }
        Ok(())
    }
    /// A checked replacement. Other classes remain intact.
    pub fn set_template(&mut self, template: DrumTemplate) -> Result<(), String> {
        let mut next = self.clone();
        next.templates.retain(|t| t.class != template.class);
        next.templates.push(template);
        next.templates.sort_by_key(|t| match t.class {
            DrumClass::Kick => 0,
            DrumClass::Snare => 1,
            DrumClass::Hat => 2,
            DrumClass::Unknown => 3,
        });
        next.validate()?;
        *self = next;
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RhythmMode {
    #[default]
    Literal,
    Quantized,
    Assist,
    StyleTransform,
}
impl RhythmMode {
    pub const ALL: &'static [Self] = &[
        Self::Literal,
        Self::Quantized,
        Self::Assist,
        Self::StyleTransform,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Literal => "Literal",
            Self::Quantized => "Quantized",
            Self::Assist => "Assist",
            Self::StyleTransform => "Style transform",
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RhythmProfile {
    #[default]
    ModernMetal,
    Breakcore,
    DrumAndBass,
    Rock,
    Electronic,
}
impl RhythmProfile {
    pub const ALL: &'static [Self] = &[
        Self::ModernMetal,
        Self::Breakcore,
        Self::DrumAndBass,
        Self::Rock,
        Self::Electronic,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::ModernMetal => "Modern metal",
            Self::Breakcore => "Breakcore",
            Self::DrumAndBass => "Drum & bass",
            Self::Rock => "Rock",
            Self::Electronic => "Electronic",
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RhythmSubdivision {
    #[default]
    Straight16,
    Straight32,
    Triplet16,
    Sextuplet,
}
impl RhythmSubdivision {
    pub const ALL: &'static [Self] = &[
        Self::Straight16,
        Self::Straight32,
        Self::Triplet16,
        Self::Sextuplet,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Straight16 => "1/16",
            Self::Straight32 => "1/32",
            Self::Triplet16 => "1/16 triplet",
            Self::Sextuplet => "Sextuplet",
        }
    }
    pub fn step_beats(self) -> f64 {
        match self {
            Self::Straight16 => 0.25,
            Self::Straight32 => 0.125,
            Self::Triplet16 | Self::Sextuplet => 1.0 / 6.0,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RhythmSettings {
    pub source: Option<Uuid>,
    pub target: Option<Uuid>,
    pub mode: RhythmMode,
    pub profile: RhythmProfile,
    pub subdivision: RhythmSubdivision,
    pub strength: f32,
    pub chaos: f32,
    pub humanize: f32,
    pub swing: f32,
    pub seed: u64,
    pub kick_note: u8,
    pub snare_note: u8,
    pub hat_note: u8,
}
impl Default for RhythmSettings {
    fn default() -> Self {
        Self {
            source: None,
            target: None,
            mode: RhythmMode::Literal,
            profile: RhythmProfile::ModernMetal,
            subdivision: RhythmSubdivision::Straight16,
            strength: 0.5,
            chaos: 0.25,
            humanize: 0.1,
            swing: 0.0,
            seed: 902_147,
            kick_note: 36,
            snare_note: 38,
            hat_note: 42,
        }
    }
}
impl RhythmSettings {
    pub fn validate(&self) -> Result<(), String> {
        if [self.strength, self.chaos, self.humanize, self.swing]
            .iter()
            .any(|v| !v.is_finite() || !(0.0..=1.0).contains(v))
            || [self.kick_note, self.snare_note, self.hat_note]
                .iter()
                .any(|p| *p > 127)
            || self.kick_note == self.snare_note
            || self.kick_note == self.hat_note
            || self.snare_note == self.hat_note
        {
            return Err("Rhythm controls must be within 0–1 and drum MIDI notes must be distinct within 0–127".into());
        }
        Ok(())
    }
    fn pitch(&self, class: DrumClass) -> Option<u8> {
        match class {
            DrumClass::Kick => Some(self.kick_note),
            DrumClass::Snare => Some(self.snare_note),
            DrumClass::Hat => Some(self.hat_note),
            DrumClass::Unknown => None,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DrumHit {
    pub index: usize,
    pub start_beat: f64,
    pub seconds: f64,
    pub velocity: f32,
    pub class: DrumClass,
    pub feature: DrumFeature,
    pub similarity: f32,
    pub ambiguity: f32,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HitCorrection {
    pub index: usize,
    pub class: Option<DrumClass>,
    pub start_beat: Option<f64>,
    pub velocity: Option<f32>,
    #[serde(default)]
    pub muted: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RapidBurst {
    pub index: usize,
    pub start_beat: f64,
    pub end_beat: f64,
    pub hit_indices: Vec<usize>,
    pub raw_count: usize,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BurstCorrection {
    pub index: usize,
    pub count: usize,
}
/// Source-local lane/range locks preserve silence as well as performed hits.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RhythmLock {
    pub class: Option<DrumClass>,
    pub start_beat: f64,
    pub end_beat: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RhythmAnalysis {
    pub signature: String,
    pub calibration_signature: String,
    pub audio_fingerprint: String,
    pub detector_version: u32,
    pub source_length_beats: f64,
    pub raw_hits: Vec<DrumHit>,
    pub raw_bursts: Vec<RapidBurst>,
    #[serde(default)]
    pub corrections: Vec<HitCorrection>,
    #[serde(default)]
    pub burst_corrections: Vec<BurstCorrection>,
    #[serde(default)]
    pub locks: Vec<RhythmLock>,
    pub warnings: Vec<String>,
}
impl RhythmAnalysis {
    pub fn validate(&self) -> Result<(), String> {
        // Historical evidence and its editorial indices remain saveable. The
        // generation boundary below separately requires the current detector.
        if self.detector_version == 0
            || self.detector_version > DETECTOR_VERSION
            || [
                &self.signature,
                &self.calibration_signature,
                &self.audio_fingerprint,
            ]
            .iter()
            .any(|s| s.is_empty() || s.len() > 256)
            || !self.source_length_beats.is_finite()
            || !(0.000_001..=4096.0).contains(&self.source_length_beats)
            || self.raw_hits.len() > MAX_HITS
            || self.raw_bursts.len() > MAX_HITS
            || self.corrections.len() > MAX_HITS
            || self.burst_corrections.len() > MAX_HITS
            || self.locks.len() > MAX_HITS
            || self.warnings.len() > 128
            || self.warnings.iter().any(|w| w.len() > 4096)
        {
            return Err("Invalid or oversized rhythm analysis".into());
        }
        let mut previous = 0.0;
        for (i, h) in self.raw_hits.iter().enumerate() {
            h.feature.validate()?;
            if h.index != i
                || !h.start_beat.is_finite()
                || h.start_beat < previous - EPS
                || h.start_beat < 0.0
                || h.start_beat >= self.source_length_beats
                || !h.seconds.is_finite()
                || !(0.0..=MAX_SECONDS).contains(&h.seconds)
                || [h.velocity, h.similarity, h.ambiguity]
                    .iter()
                    .any(|v| !v.is_finite() || !(0.0..=1.0).contains(v))
            {
                return Err("Invalid raw rhythm hit evidence".into());
            }
            previous = h.start_beat;
        }
        for (i, b) in self.raw_bursts.iter().enumerate() {
            if b.index != i
                || b.raw_count != b.hit_indices.len()
                || !(2..=32).contains(&b.raw_count)
                || !b.start_beat.is_finite()
                || !b.end_beat.is_finite()
                || b.start_beat < 0.0
                || b.end_beat <= b.start_beat
                || b.end_beat > self.source_length_beats + EPS
                || b.hit_indices.iter().any(|h| *h >= self.raw_hits.len())
                || b.hit_indices.windows(2).any(|p| p[0] >= p[1])
                || self.raw_bursts[..i]
                    .iter()
                    .any(|p| p.hit_indices.iter().any(|h| b.hit_indices.contains(h)))
            {
                return Err("Invalid rapid-pulse grouping evidence".into());
            }
            if b.hit_indices
                .iter()
                .any(|index| self.raw_hits[*index].class != DrumClass::Kick)
                || (self.raw_hits[b.hit_indices[0]].start_beat - b.start_beat).abs() > EPS
                || self.raw_hits[*b.hit_indices.last().unwrap()].start_beat >= b.end_beat
                || b.hit_indices.windows(2).any(|pair| {
                    pair[1] != pair[0] + 1
                        || !(0.018..=0.18).contains(
                            &(self.raw_hits[pair[1]].seconds - self.raw_hits[pair[0]].seconds),
                        )
                })
            {
                return Err(
                    "Rapid-pulse groups must match consecutive measured kick onsets".into(),
                );
            }
        }
        for (i, c) in self.corrections.iter().enumerate() {
            if c.index >= self.raw_hits.len()
                || self.corrections[..i].iter().any(|p| p.index == c.index)
                || c.start_beat
                    .is_some_and(|t| !t.is_finite() || t < 0.0 || t >= self.source_length_beats)
                || c.velocity
                    .is_some_and(|v| !v.is_finite() || !(0.0..=1.0).contains(&v))
            {
                return Err("Invalid rhythm hit correction".into());
            }
        }
        for (i, c) in self.burst_corrections.iter().enumerate() {
            if c.index >= self.raw_bursts.len()
                || !(1..=32).contains(&c.count)
                || self.burst_corrections[..i]
                    .iter()
                    .any(|p| p.index == c.index)
            {
                return Err("Rapid kick count must be 1–32 for a saved burst".into());
            }
        }
        for lock in &self.locks {
            validate_lock(lock, self.source_length_beats)?;
        }
        self.effective_hits_unchecked()?;
        Ok(())
    }
    pub fn effective_hits(&self) -> Result<Vec<DrumHit>, String> {
        self.validate()?;
        self.effective_hits_unchecked()
    }
    fn effective_hits_unchecked(&self) -> Result<Vec<DrumHit>, String> {
        let mut hits = self.raw_hits.clone();
        for correction in &self.corrections {
            let h = &mut hits[correction.index];
            if let Some(c) = correction.class {
                h.class = c;
            }
            if let Some(t) = correction.start_beat {
                h.start_beat = t;
            }
            if let Some(v) = correction.velocity {
                h.velocity = v;
            }
            if correction.muted {
                h.velocity = 0.0;
            }
        }
        for correction in &self.burst_corrections {
            let burst = &self.raw_bursts[correction.index];
            let members: Vec<_> = burst.hit_indices.iter().map(|i| hits[*i].clone()).collect();
            if members
                .iter()
                .any(|h| h.class != DrumClass::Kick || h.velocity <= 0.0)
            {
                return Err("Corrected rapid counts require every pulse in that burst to remain an audible kick".into());
            }
            for i in &burst.hit_indices {
                hits[*i].velocity = 0.0;
            }
            let first = members.first().unwrap();
            let last = members.last().unwrap();
            let spacing = if correction.count > 1 {
                (last.start_beat - first.start_beat) / (correction.count - 1) as f64
            } else {
                0.0
            };
            for i in 0..correction.count {
                let mut h = members[i * members.len() / correction.count].clone();
                h.index = MAX_HITS + correction.index * 32 + i;
                h.start_beat = first.start_beat + spacing * i as f64;
                hits.push(h);
            }
        }
        hits.retain(|h| h.velocity > 0.0);
        if hits.len() > MAX_HITS {
            return Err("Corrected rhythm exceeds 8192 hits. Select a shorter recording".into());
        }
        hits.sort_by(|a, b| {
            a.start_beat
                .total_cmp(&b.start_beat)
                .then(a.index.cmp(&b.index))
        });
        Ok(hits)
    }
}
fn validate_lock(lock: &RhythmLock, length: f64) -> Result<(), String> {
    if lock.class == Some(DrumClass::Unknown)
        || !lock.start_beat.is_finite()
        || !lock.end_beat.is_finite()
        || lock.start_beat < 0.0
        || lock.end_beat <= lock.start_beat
        || lock.end_beat > length + EPS
    {
        return Err(
            "Choose an ordered rhythm lock span inside the source; Unknown is not a drum lane"
                .into(),
        );
    }
    Ok(())
}
fn hit_in_lock(h: &DrumHit, l: &RhythmLock) -> bool {
    h.start_beat >= l.start_beat - EPS
        && h.start_beat < l.end_beat - EPS
        && l.class.is_none_or(|c| c == h.class)
}
fn check_editorial_locks(before: &RhythmAnalysis, after: &RhythmAnalysis) -> Result<(), String> {
    let a = before.effective_hits()?;
    let b = after.effective_hits()?;
    for lock in &before.locks {
        let x: Vec<_> = a.iter().filter(|h| hit_in_lock(h, lock)).collect();
        let y: Vec<_> = b.iter().filter(|h| hit_in_lock(h, lock)).collect();
        if x != y {
            return Err("Unlock this rhythm lane/range before changing its hits or rests".into());
        }
    }
    Ok(())
}
pub fn set_hit_correction(
    analysis: &mut RhythmAnalysis,
    correction: &HitCorrection,
) -> Result<bool, String> {
    let mut next = analysis.clone();
    next.corrections.retain(|c| c.index != correction.index);
    if correction.class.is_some()
        || correction.start_beat.is_some()
        || correction.velocity.is_some()
        || correction.muted
    {
        next.corrections.push(correction.clone());
    }
    next.corrections.sort_by_key(|c| c.index);
    next.validate()?;
    check_editorial_locks(analysis, &next)?;
    let changed = *analysis != next;
    *analysis = next;
    Ok(changed)
}
pub fn set_burst_count(
    analysis: &mut RhythmAnalysis,
    index: usize,
    count: usize,
) -> Result<bool, String> {
    let mut next = analysis.clone();
    next.burst_corrections.retain(|c| c.index != index);
    if next
        .raw_bursts
        .get(index)
        .is_none_or(|b| b.raw_count != count)
    {
        next.burst_corrections
            .push(BurstCorrection { index, count });
    }
    next.validate()?;
    check_editorial_locks(analysis, &next)?;
    let changed = *analysis != next;
    *analysis = next;
    Ok(changed)
}
pub fn set_lock(
    analysis: &mut RhythmAnalysis,
    lock: RhythmLock,
    enabled: bool,
) -> Result<bool, String> {
    validate_lock(&lock, analysis.source_length_beats)?;
    let mut next = analysis.clone();
    next.locks.retain(|l| *l != lock);
    if enabled {
        next.locks.push(lock);
    }
    next.validate()?;
    let changed = *analysis != next;
    *analysis = next;
    Ok(changed)
}

fn fingerprint(prefix: &str, bytes: &[u8]) -> String {
    let h = bytes.iter().fold(14_695_981_039_346_656_037u64, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(1_099_511_628_211)
    });
    format!("{prefix}-{h:016x}")
}
pub fn source_signature(project: &Project, source: &Clip) -> String {
    let role = project
        .tracks
        .iter()
        .find(|t| t.clips.iter().any(|c| c.id == source.id))
        .and_then(|t| t.role.as_deref())
        .unwrap_or("Drums");
    fingerprint(
        "rhythm-source-v2",
        crate::ideas::source_signature(project, source, role).as_bytes(),
    )
}
fn validate_wave_cancellable(wave: &WaveData, cancel: Option<&AtomicBool>) -> Result<(), String> {
    cancelled(cancel)?;
    if !(8_000..=192_000).contains(&wave.sample_rate)
        || wave.samples.is_empty()
        || wave.duration_seconds() > MAX_SECONDS
    {
        return Err(
            "Rhythm analysis needs finite audio at 8–192 kHz, at most two minutes per window"
                .into(),
        );
    }
    for (i, sample) in wave.samples.iter().enumerate() {
        if i % 4096 == 0 {
            cancelled(cancel)?;
        }
        if sample.iter().any(|value| !value.is_finite()) {
            return Err("Rhythm audio contains nonfinite samples".into());
        }
    }
    Ok(())
}
pub fn waveform_fingerprint(wave: &WaveData) -> Result<String, String> {
    waveform_fingerprint_cancellable(wave, None)
}
pub fn waveform_fingerprint_cancellable(
    wave: &WaveData,
    cancel: Option<&AtomicBool>,
) -> Result<String, String> {
    validate_wave_cancellable(wave, cancel)?;
    let mut h = 14_695_981_039_346_656_037u64;
    for b in wave
        .sample_rate
        .to_le_bytes()
        .into_iter()
        .chain((wave.samples.len() as u64).to_le_bytes())
    {
        h = (h ^ u64::from(b)).wrapping_mul(1_099_511_628_211);
    }
    for (i, s) in wave.samples.iter().enumerate() {
        if i % 4096 == 0 {
            cancelled(cancel)?;
        }
        for v in s {
            for b in v.to_bits().to_le_bytes() {
                h = (h ^ u64::from(b)).wrapping_mul(1_099_511_628_211);
            }
        }
    }
    Ok(format!("wave-v1-{h:016x}"))
}
fn cancelled(cancel: Option<&AtomicBool>) -> Result<(), String> {
    if cancel.is_some_and(|c| c.load(Ordering::Acquire)) {
        Err("Rhythm operation cancelled".into())
    } else {
        Ok(())
    }
}
struct AcousticHit {
    seconds: f64,
    velocity: f32,
    feature: DrumFeature,
}
fn mono_resampled(wave: &WaveData, cancel: Option<&AtomicBool>) -> Result<Vec<f32>, String> {
    let mut means = [0.0_f64; 3];
    let mut powers = [0.0_f64; 3];
    let mut frames = 0.0_f64;
    for samples in wave.samples.chunks(4096) {
        cancelled(cancel)?;
        for sample in samples {
            let left = f64::from(sample[0]);
            let right = f64::from(sample[1]);
            frames += 1.0;
            for (index, value) in [left, right, (left + right) * 0.5].into_iter().enumerate() {
                let delta = value - means[index];
                means[index] += delta / frames;
                powers[index] += delta * (value - means[index]);
            }
        }
    }
    // A constant recording offset is not a drum's low-frequency body. Remove it
    // before both onset energy and FFT features. If the stereo AC signal cancels,
    // use its stronger channel instead of inventing or losing acoustic evidence.
    let channel = if powers[2] < powers[0].max(powers[1]) * 0.1 {
        usize::from(powers[1] > powers[0])
    } else {
        2
    };
    let sample = |index: usize| {
        let s = wave.samples[index];
        let value = if channel < 2 {
            f64::from(s[channel])
        } else {
            (f64::from(s[0]) + f64::from(s[1])) * 0.5
        };
        value - means[channel]
    };
    if wave.sample_rate as usize == FEATURE_RATE {
        let mut mono = Vec::with_capacity(wave.samples.len());
        for start in (0..wave.samples.len()).step_by(4096) {
            cancelled(cancel)?;
            mono.extend((start..(start + 4096).min(wave.samples.len())).map(|i| sample(i) as f32));
        }
        return Ok(mono);
    }
    // Box averaging attenuated an otherwise identical 4.7 kHz hat differently
    // at each capture rate, changing its normalized velocity. A windowed-sinc
    // low-pass keeps the acoustic passband while rejecting frequencies that
    // would alias into a different drum band. Fractional phases reuse kernels;
    // all work is offline and bounded by the validated recording duration.
    let ratio = f64::from(wave.sample_rate) / FEATURE_RATE as f64;
    let radius = (12.0 * ratio.max(1.0)).ceil() as isize;
    let cutoff = 0.45 / ratio.max(1.0);
    let count = (wave.duration_seconds() * FEATURE_RATE as f64).ceil() as usize;
    let mut mono = Vec::with_capacity(count);
    let mut kernels = std::collections::HashMap::<u64, Vec<f64>>::new();
    for i in 0..count {
        if i % 256 == 0 {
            cancelled(cancel)?;
        }
        let position = i as f64 * ratio;
        let center = position.floor() as isize;
        let fraction = position - center as f64;
        let key = (fraction * 1_000_000.0).round() as u64;
        let kernel = kernels.entry(key).or_insert_with(|| {
            (-radius..=radius)
                .map(|offset| {
                    let x = offset as f64 - fraction;
                    let sinc = if x.abs() < 1e-12 {
                        2.0 * cutoff
                    } else {
                        (2.0 * std::f64::consts::PI * cutoff * x).sin() / (std::f64::consts::PI * x)
                    };
                    let window =
                        0.5 + 0.5 * (std::f64::consts::PI * x / (radius as f64 + 1.0)).cos();
                    sinc * window
                })
                .collect()
        });
        let mut sum = 0.0_f64;
        let mut weights = 0.0_f64;
        for (index, weight) in kernel.iter().enumerate() {
            let source = center + index as isize - radius;
            if source >= 0 && (source as usize) < wave.samples.len() {
                sum += sample(source as usize) * weight;
                weights += weight;
            }
        }
        mono.push(if weights.abs() > 1e-12 {
            (sum / weights) as f32
        } else {
            0.0
        });
    }
    cancelled(cancel)?;
    Ok(mono)
}
/// 512-point Hann FFT, normalized bands below 250 Hz / 250–2500 Hz / above 2500 Hz.
fn feature(mono: &[f32], start: usize) -> DrumFeature {
    const N: usize = 512;
    let mut re = [0.0f32; N];
    let mut im = [0.0f32; N];
    let mut crossings = 0usize;
    let mut first = 0.0;
    let mut tail = 0.0;
    let mut peak = 0.0f32;
    let mut peak_at = 0usize;
    for (i, value) in re.iter_mut().enumerate() {
        let v = mono.get(start + i).copied().unwrap_or(0.0);
        *value = v * (0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / (N - 1) as f32).cos());
        if i > 0 && v.signum() != mono.get(start + i - 1).copied().unwrap_or(0.0).signum() {
            crossings += 1;
        }
        if i < N / 4 {
            first += v * v;
        }
        if i >= N * 3 / 4 {
            tail += v * v;
        }
        if v.abs() > peak {
            peak = v.abs();
            peak_at = i;
        }
    }
    let mut j = 0;
    for i in 1..N {
        let mut bit = N >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut size = 2;
    while size <= N {
        let angle = -std::f32::consts::TAU / size as f32;
        let wr0 = angle.cos();
        let wi0 = angle.sin();
        for base in (0..N).step_by(size) {
            let (mut wr, mut wi) = (1.0, 0.0);
            for k in 0..size / 2 {
                let a = base + k;
                let b = a + size / 2;
                let tr = wr * re[b] - wi * im[b];
                let ti = wr * im[b] + wi * re[b];
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
                let nr = wr * wr0 - wi * wi0;
                wi = wr * wi0 + wi * wr0;
                wr = nr;
            }
        }
        size *= 2;
    }
    let (mut low, mut mid, mut high, mut weighted) = (0.0, 0.0, 0.0, 0.0);
    for k in 1..=N / 2 {
        let e = re[k] * re[k] + im[k] * im[k];
        let hz = k as f32 * FEATURE_RATE as f32 / N as f32;
        if hz < 250.0 {
            low += e;
        } else if hz < 2500.0 {
            mid += e;
        } else {
            high += e;
        }
        weighted += e * hz;
    }
    let total = (low + mid + high).max(1e-20);
    DrumFeature {
        low_energy: (low / total).clamp(0.0, 1.0),
        mid_energy: (mid / total).clamp(0.0, 1.0),
        high_energy: (high / total).clamp(0.0, 1.0),
        centroid: (weighted / total / (FEATURE_RATE as f32 * 0.5)).clamp(0.0, 1.0),
        zero_crossing: crossings as f32 / (N - 1) as f32,
        attack: peak_at as f32 / (N - 1) as f32,
        decay: (tail / (first + tail + 1e-20)).clamp(0.0, 1.0),
        transient: (first / (first + tail + 1e-20)).clamp(0.0, 1.0),
    }
}
fn acoustic_hits(wave: &WaveData, cancel: Option<&AtomicBool>) -> Result<Vec<AcousticHit>, String> {
    cancelled(cancel)?;
    validate_wave_cancellable(wave, cancel)?;
    let mono = mono_resampled(wave, cancel)?;
    let hop = 24;
    let window = 144;
    let mut envelope = Vec::with_capacity(mono.len().div_ceil(hop));
    let mut sum = 0.0f64;
    for (i, v) in mono.iter().enumerate() {
        sum += f64::from(*v) * f64::from(*v);
        if i >= window {
            let old = f64::from(mono[i - window]);
            sum -= old * old;
        }
        if i % hop == hop - 1 {
            envelope.push((sum.max(0.0) / window as f64).sqrt() as f32);
        }
    }
    if envelope.len() < 8 {
        return Ok(Vec::new());
    }
    let mut levels = envelope.clone();
    levels.sort_by(f32::total_cmp);
    let noise = levels[levels.len() / 4];
    let maximum = levels.last().copied().unwrap_or(0.0);
    // Capture gain is not a musical-strength control. Estimate the background
    // from the lower envelope quartile and require a local rise above that
    // floor, so a clean quiet tap has the same eligibility as a louder one.
    // The tiny numerical guard rejects float residue, far below PCM mic levels.
    if maximum <= 1e-8 {
        return Ok(Vec::new());
    }
    let threshold = (noise * 3.5).max(1e-9).max(maximum * 0.075);
    let mut hits = Vec::new();
    let mut last = 0usize;
    for i in 3..envelope.len().saturating_sub(3) {
        if i % 256 == 0 {
            cancelled(cancel)?;
        }
        let peak = envelope[i];
        if peak < threshold || hits.len() > MAX_HITS {
            continue;
        }
        if (i - 3..=i + 3).any(|j| envelope[j] > peak || (j < i && envelope[j] == peak)) {
            continue;
        }
        let trough = envelope[i.saturating_sub(18)..i]
            .iter()
            .copied()
            .fold(f32::INFINITY, f32::min);
        if peak < trough * 1.7
            || peak - trough < threshold * 0.35
            || (!hits.is_empty() && i - last < 10)
        {
            continue;
        }
        let mut onset = i;
        while onset > 0 && i - onset < 12 && envelope[onset - 1] > peak * 0.24 {
            onset -= 1;
        }
        let sample = (onset * hop).saturating_sub(window / 3);
        let seconds = sample as f64 / FEATURE_RATE as f64;
        if hits
            .last()
            .is_some_and(|h: &AcousticHit| seconds - h.seconds < 0.018)
        {
            continue;
        }
        hits.push(AcousticHit {
            seconds,
            velocity: (peak / maximum).sqrt().clamp(0.08, 1.0),
            feature: feature(&mono, sample),
        });
        last = i;
    }
    if hits.len() > MAX_HITS {
        return Err("Rhythm contains more than 8192 transients. Select a shorter window".into());
    }
    Ok(hits)
}
fn feature_distance(a: &DrumFeature, b: &DrumFeature) -> f32 {
    let weights = [1.4, 1.0, 1.3, 1.0, 0.9, 0.25, 0.3, 0.3];
    a.values()
        .iter()
        .zip(b.values())
        .zip(weights)
        .map(|((a, b), w)| (a - b).abs() * w)
        .sum::<f32>()
        / weights.iter().sum::<f32>()
}
pub fn calibrate_cancellable(
    wave: &WaveData,
    class: DrumClass,
    bank: &DrumCalibration,
    cancel: Option<&AtomicBool>,
) -> Result<DrumTemplate, String> {
    cancelled(cancel)?;
    bank.validate()?;
    validate_wave_cancellable(wave, cancel)?;
    if class == DrumClass::Unknown {
        return Err("Choose Kick, Snare or Hat for calibration".into());
    }
    if wave
        .samples
        .iter()
        .any(|s| s.iter().any(|v| v.abs() >= 0.9995))
    {
        return Err(
            "Calibration recording is clipped. Lower input gain and record four separated sounds"
                .into(),
        );
    }
    let hits = acoustic_hits(wave, cancel)?;
    if !(4..=128).contains(&hits.len())
        || hits.windows(2).any(|p| p[1].seconds - p[0].seconds < 0.12)
    {
        return Err("Calibration needs at least four clearly separated real onsets (120 ms apart), up to 128".into());
    }
    let mut mean = [0.0; 8];
    for h in &hits {
        for (i, v) in h.feature.values().iter().enumerate() {
            mean[i] += *v / hits.len() as f32;
        }
    }
    let mut spread = [0.0; 8];
    for h in &hits {
        for (i, v) in h.feature.values().iter().enumerate() {
            spread[i] += (*v - mean[i]).powi(2) / hits.len() as f32;
        }
    }
    for v in &mut spread {
        *v = v.sqrt().clamp(0.0, 1.0);
    }
    let template = DrumTemplate {
        detector_version: DETECTOR_VERSION,
        class,
        sample_count: hits.len(),
        mean: DrumFeature::from_values(mean),
        spread: DrumFeature::from_values(spread),
        source_fingerprint: waveform_fingerprint_cancellable(wave, cancel)?,
        duration_seconds: wave.duration_seconds(),
    };
    let mut checked = bank.clone();
    checked.set_template(template.clone())?;
    Ok(template)
}
fn classify(feature: &DrumFeature, bank: &DrumCalibration) -> (DrumClass, f32, f32) {
    let mut distances: Vec<_> = bank
        .templates
        .iter()
        .filter(|t| t.detector_version == DETECTOR_VERSION)
        .map(|t| {
            let distance = feature_distance(feature, &t.mean);
            (t.class, distance, t)
        })
        .collect();
    distances.sort_by(|a, b| a.1.total_cmp(&b.1));
    let Some((class, distance, template)) = distances.first() else {
        return (DrumClass::Unknown, 0.0, 1.0);
    };
    let tolerance =
        (template.spread.values().iter().sum::<f32>() / 8.0 * 2.5 + 0.13).clamp(0.13, 0.25);
    let second = distances.get(1).map(|d| d.1).unwrap_or(1.0);
    let ambiguity = (1.0 - (second - distance) / 0.12).clamp(0.0, 1.0);
    let similarity = (1.0 - distance / 0.45).clamp(0.0, 1.0);
    // A broad band match alone cannot turn an unfamiliar timbre into a named drum.
    // Retain outliers even when one template happens to be the closest available.
    let limits = [0.30, 0.30, 0.30, 0.12, 0.10, 0.30, 0.40, 0.40];
    let outlier = feature
        .values()
        .iter()
        .zip(template.mean.values())
        .zip(template.spread.values())
        .zip(limits)
        .any(|(((value, mean), spread), limit)| (value - mean).abs() > limit + spread * 3.0);
    (
        if *distance > tolerance || second - distance < 0.055 || outlier {
            DrumClass::Unknown
        } else {
            *class
        },
        similarity,
        ambiguity,
    )
}
pub fn analyze_cancellable(
    project: &Project,
    source: &Clip,
    wave: &WaveData,
    bank: &DrumCalibration,
    cancel: Option<&AtomicBool>,
) -> Result<RhythmAnalysis, String> {
    cancelled(cancel)?;
    bank.validate()?;
    if !matches!(source.content, ClipContent::Audio { .. })
        || !project
            .tracks
            .iter()
            .any(|t| t.kind == TrackKind::Idea && t.clips.iter().any(|c| c.id == source.id))
    {
        return Err("Rhythm Capture analyzes audio clips on Idea tracks".into());
    }
    if !source.length_beats.is_finite() || !(0.000_001..=4096.0).contains(&source.length_beats) {
        return Err("Select a rhythm window of at most 4096 beats".into());
    }
    let detected = acoustic_hits(wave, cancel)?;
    let mut raw_hits = Vec::new();
    for h in detected {
        let start_beat = project.advance_beats(source.start_beat, h.seconds) - source.start_beat;
        if start_beat < source.length_beats - EPS {
            let (class, similarity, ambiguity) = classify(&h.feature, bank);
            raw_hits.push(DrumHit {
                index: raw_hits.len(),
                start_beat,
                seconds: h.seconds,
                velocity: h.velocity,
                class,
                feature: h.feature,
                similarity,
                ambiguity,
            });
        }
    }
    let mut raw_bursts = Vec::new();
    let mut index = 0;
    while index < raw_hits.len() {
        let start = index;
        while index + 1 < raw_hits.len()
            && raw_hits[index].class == DrumClass::Kick
            && raw_hits[index + 1].class == DrumClass::Kick
            && (0.018..=0.18).contains(&(raw_hits[index + 1].seconds - raw_hits[index].seconds))
            && index + 1 - start < 32
        {
            index += 1;
        }
        if index > start {
            let spacing = raw_hits[index].seconds - raw_hits[index - 1].seconds;
            let end = (project.advance_beats(source.start_beat, raw_hits[index].seconds + spacing)
                - source.start_beat)
                .min(source.length_beats);
            raw_bursts.push(RapidBurst {
                index: raw_bursts.len(),
                start_beat: raw_hits[start].start_beat,
                end_beat: end,
                hit_indices: (start..=index).collect(),
                raw_count: index - start + 1,
            });
        }
        index += 1;
    }
    let mut warnings=vec!["Acoustic similarity measures resemblance to your calibration, not a probability of musical intent".into()];
    if DrumClass::ALL.iter().any(|class| !bank.has(*class)) {
        warnings.push("Calibrate Kick, Snare and Hat for reliable separation. Missing or ambiguous sounds remain Unknown".into());
    }
    if bank
        .templates
        .iter()
        .any(|template| template.detector_version != DETECTOR_VERSION)
    {
        warnings.push("Earlier detector calibration is preserved but not used for new classification. Re-record four separated sounds for each outdated class".into());
    }
    if raw_hits.iter().any(|h| h.class == DrumClass::Unknown) {
        warnings.push(
            "Review Unknown hits: explicitly assign a class or mute them before generating MIDI"
                .into(),
        );
    }
    if raw_hits.is_empty() {
        warnings.push(
            "No clear onsets found. Quiet or continuous noise is not converted into invented kicks"
                .into(),
        );
    }
    let result = RhythmAnalysis {
        signature: source_signature(project, source),
        calibration_signature: bank.signature(),
        audio_fingerprint: waveform_fingerprint_cancellable(wave, cancel)?,
        detector_version: DETECTOR_VERSION,
        source_length_beats: source.length_beats,
        raw_hits,
        raw_bursts,
        corrections: vec![],
        burst_corrections: vec![],
        locks: vec![],
        warnings,
    };
    result.validate()?;
    Ok(result)
}

#[derive(Clone, Debug)]
pub struct RhythmCandidate {
    pub name: String,
    pub notes: Vec<Note>,
    pub explanations: Vec<String>,
}
#[derive(Clone, Debug)]
pub struct RhythmPreview {
    pub signature: String,
    pub settings: RhythmSettings,
    pub candidates: Vec<RhythmCandidate>,
    pub warnings: Vec<String>,
}
fn resolved<'a>(
    project: &'a Project,
    settings: &RhythmSettings,
) -> Result<(&'a Clip, &'a RhythmAnalysis), String> {
    settings.validate()?;
    let id = settings
        .source
        .ok_or("Choose an analyzed rhythm Idea recording")?;
    let source = project
        .find_clip(id)
        .ok_or("The rhythm recording no longer exists")?;
    if !project
        .tracks
        .iter()
        .any(|t| t.kind == TrackKind::Idea && t.clips.iter().any(|c| c.id == id))
        || !matches!(source.content, ClipContent::Audio { .. })
    {
        return Err("Choose audio on an Idea layer for Rhythm Capture".into());
    }
    let analysis = project
        .raw_idea(id)
        .and_then(|i| i.rhythm.as_ref())
        .ok_or("Analyze this rhythm recording first")?;
    analysis.validate()?;
    if analysis.detector_version != DETECTOR_VERSION
        || analysis.signature != source_signature(project, source)
        || analysis.calibration_signature != project.drum_calibration.signature()
        || (analysis.source_length_beats - source.length_beats).abs() > EPS
    {
        return Err("Rhythm evidence is stale after source, timing, tempo, role or calibration changes. Analyze again".into());
    }
    Ok((source, analysis))
}
pub fn input_signature(project: &Project, settings: &RhythmSettings) -> String {
    let source = settings.source.and_then(|id| project.find_clip(id));
    let idea = settings.source.and_then(|id| project.raw_idea(id));
    let sections: Vec<_> = project
        .sections
        .iter()
        .filter(|s| {
            s.locked
                || source.is_some_and(|c| {
                    s.start_beat < c.end_beat() && s.start_beat + s.length_beats > c.start_beat
                })
        })
        .map(|s| (s.id, s.start_beat, s.length_beats, s.locked, &s.design))
        .collect();
    let target = settings
        .target
        .and_then(|id| project.find_track(id))
        .map(|t| (t.id, &t.plugin, &t.native_instrument, &t.effects));
    fingerprint(
        "rhythm-input-v1",
        &serde_json::to_vec(&(
            settings,
            source.map(|s| source_signature(project, s)),
            idea,
            project.drum_calibration.signature(),
            sections,
            target,
        ))
        .unwrap_or_default(),
    )
}
fn generation_locks(
    project: &Project,
    source: &Clip,
    analysis: &RhythmAnalysis,
) -> Vec<RhythmLock> {
    let mut locks = analysis.locks.clone();
    if source.locked
        || project
            .raw_idea(source.id)
            .is_some_and(|i| i.settings.locked || i.settings.lock_rhythm)
    {
        locks.push(RhythmLock {
            class: None,
            start_beat: 0.0,
            end_beat: source.length_beats,
        });
    }
    for section in project.sections.iter().filter(|s| s.locked) {
        let a = (section.start_beat - source.start_beat).max(0.0);
        let b = (section.start_beat + section.length_beats - source.start_beat)
            .min(source.length_beats);
        if b > a {
            locks.push(RhythmLock {
                class: None,
                start_beat: a,
                end_beat: b,
            });
        }
    }
    locks
}
fn locked_time(class: DrumClass, time: f64, locks: &[RhythmLock]) -> bool {
    locks.iter().any(|l| {
        l.class.is_none_or(|c| c == class) && time >= l.start_beat - EPS && time < l.end_beat - EPS
    })
}
struct Seed(u64);
impl Seed {
    fn unit(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut x = self.0;
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
        ((x ^ (x >> 31)) >> 40) as f32 / 16_777_216.0
    }
}
fn note(
    settings: &RhythmSettings,
    class: DrumClass,
    start: f64,
    velocity: f32,
    length: f64,
) -> Note {
    Note {
        pitch: settings.pitch(class).unwrap(),
        start_beat: start,
        length_beats: 0.08f64.min((length - start).max(EPS)),
        velocity,
        string_position: None,
    }
}
fn quantized(time: f64, settings: &RhythmSettings) -> f64 {
    let step = settings.subdivision.step_beats();
    let index = (time / step).round();
    index * step
        + if (index as i64) % 2 != 0 {
            f64::from(settings.swing) * step * 0.45
        } else {
            0.0
        }
}
pub fn generate(project: &Project, settings: &RhythmSettings) -> Result<RhythmPreview, String> {
    generate_cancellable(project, settings, None)
}
pub fn generate_cancellable(
    project: &Project,
    settings: &RhythmSettings,
    cancel: Option<&AtomicBool>,
) -> Result<RhythmPreview, String> {
    cancelled(cancel)?;
    let (source, analysis) = resolved(project, settings)?;
    let hits = analysis.effective_hits()?;
    if hits.is_empty() {
        return Err("No audible rhythm hits remain. Review the recording and corrections".into());
    }
    if hits.iter().any(|h| h.class == DrumClass::Unknown) {
        return Err("Correct or mute every Unknown rhythm hit before generating MIDI; no kick fallback is inferred".into());
    }
    let locks = generation_locks(project, source, analysis);
    let length = source.length_beats;
    let step = settings.subdivision.step_beats();
    if length / step > 32_768.0 {
        return Err("Rhythm grid exceeds 32768 steps. Select a shorter recording".into());
    }
    let variants = if matches!(settings.mode, RhythmMode::Literal | RhythmMode::Quantized) {
        1
    } else {
        3
    };
    let mut candidates = Vec::new();
    for variant in 0..variants {
        cancelled(cancel)?;
        let mut rng = Seed(settings.seed.wrapping_add(variant as u64 * 131_071));
        let mut notes = Vec::with_capacity(hits.len());
        let mut explanations = vec![format!(
            "{} performed hits; immutable raw evidence retained",
            hits.len()
        )];
        for hit in &hits {
            let locked = locked_time(hit.class, hit.start_beat, &locks);
            let mut time = hit.start_beat;
            let mut velocity = hit.velocity;
            if !locked && settings.mode != RhythmMode::Literal {
                let amount = if settings.mode == RhythmMode::Quantized {
                    1.0
                } else {
                    f64::from(settings.strength)
                };
                time += (quantized(time, settings) - time) * amount;
                if settings.mode != RhythmMode::Quantized {
                    time += f64::from((rng.unit() - 0.5) * settings.humanize * settings.strength)
                        * step
                        * 0.3;
                    velocity = (velocity
                        + (rng.unit() - 0.5) * settings.humanize * settings.strength * 0.18)
                        .clamp(0.08, 1.0);
                }
                time = time.clamp(0.0, (length - 0.001).max(0.0));
                if locked_time(hit.class, time, &locks) {
                    time = hit.start_beat;
                    velocity = hit.velocity;
                }
            }
            notes.push(note(settings, hit.class, time, velocity, length));
        }
        let mut added = 0usize;
        if matches!(
            settings.mode,
            RhythmMode::Assist | RhythmMode::StyleTransform
        ) && settings.strength > 0.35
        {
            let intensity = (settings.strength - 0.35) / 0.65;
            let bar = project.beats_per_bar();
            let grid = (length / step).ceil() as usize;
            for index in 0..grid {
                if index % 128 == 0 {
                    cancelled(cancel)?;
                }
                let time = index as f64 * step;
                if time >= length - EPS {
                    break;
                }
                let absolute = source.start_beat + time;
                let activity = project
                    .sections
                    .iter()
                    .find(|section| {
                        absolute >= section.start_beat
                            && absolute < section.start_beat + section.length_beats
                    })
                    .map(|section| {
                        section.design.drum_activity * (0.5 + section.design.energy * 0.5)
                    })
                    .unwrap_or(0.5);
                let phase = time.rem_euclid(bar);
                let beat = time.rem_euclid(1.0);
                let near = |v: f64| (phase - v).abs() < step * 0.45;
                let quarter = beat < step * 0.25;
                let (class, probability) = match settings.profile {
                    RhythmProfile::ModernMetal => {
                        if variant == 2 && near(bar - 0.5) {
                            (DrumClass::Snare, 0.45)
                        } else {
                            (
                                DrumClass::Kick,
                                if index % 2 == variant % 2 { 0.75 } else { 0.25 },
                            )
                        }
                    }
                    RhythmProfile::Breakcore => {
                        let class = if rng.unit() < 0.45 {
                            DrumClass::Snare
                        } else if rng.unit() < 0.55 {
                            DrumClass::Hat
                        } else {
                            DrumClass::Kick
                        };
                        (class, 0.25 + settings.chaos * 0.65)
                    }
                    RhythmProfile::DrumAndBass => {
                        if near(1.0) || near(3.0) {
                            (DrumClass::Snare, 0.95)
                        } else if near(0.0) || near(2.5) {
                            (DrumClass::Kick, 0.9)
                        } else {
                            (DrumClass::Hat, if index % 2 == 0 { 0.8 } else { 0.2 })
                        }
                    }
                    RhythmProfile::Rock => {
                        if quarter && (near(1.0) || near(3.0)) {
                            (DrumClass::Snare, 0.9)
                        } else if quarter && (near(0.0) || near(2.0)) {
                            (DrumClass::Kick, 0.9)
                        } else {
                            (DrumClass::Hat, if index % 2 == 0 { 0.65 } else { 0.0 })
                        }
                    }
                    RhythmProfile::Electronic => {
                        if quarter {
                            (DrumClass::Kick, 0.9)
                        } else if index % 2 == 0 {
                            (DrumClass::Hat, 0.75)
                        } else {
                            (DrumClass::Snare, 0.12)
                        }
                    }
                };
                let probability = probability * intensity * activity * 1.7;
                if locked_time(class, time, &locks) || rng.unit() > probability {
                    continue;
                }
                let pitch = settings.pitch(class).unwrap();
                if notes
                    .iter()
                    .any(|n| n.pitch == pitch && (n.start_beat - time).abs() < step * 0.48)
                {
                    continue;
                }
                let mut actual = time;
                if settings.profile == RhythmProfile::Breakcore {
                    actual +=
                        (f64::from(rng.unit() - 0.5) * step * f64::from(settings.chaos) * 0.4)
                            .max(-time);
                }
                actual = actual.clamp(0.0, (length - 0.001).max(0.0));
                if locked_time(class, actual, &locks) {
                    continue;
                }
                let velocity = (0.35 + rng.unit() * 0.45 + activity * 0.1).clamp(0.08, 0.95);
                notes.push(note(settings, class, actual, velocity, length));
                added += 1;
                if notes.len() > MAX_HITS {
                    return Err(
                        "Developed rhythm exceeds 8192 MIDI hits. Reduce strength or range".into(),
                    );
                }
            }
        }
        notes.sort_by(|a, b| {
            a.start_beat
                .total_cmp(&b.start_beat)
                .then(a.pitch.cmp(&b.pitch))
        });
        explanations.push(if settings.mode == RhythmMode::Literal {
            "Literal preserves corrected performed timing, velocity and count exactly".into()
        } else if settings.mode == RhythmMode::Quantized {
            "Quantized changes timing only; lane identity, velocity and count are retained".into()
        } else {
            format!(
                "{} profile added {added} hits; performed skeleton remains identifiable",
                settings.profile.name()
            )
        });
        if !locks.is_empty() {
            explanations.push("Locked lane/range hits and rests remain exact".into());
        }
        if settings.strength <= 0.35
            && matches!(
                settings.mode,
                RhythmMode::Assist | RhythmMode::StyleTransform
            )
        {
            explanations.push("Low transformation strength adds no new hits".into());
        }
        candidates.push(RhythmCandidate {
            name: if variants == 1 {
                settings.mode.name().into()
            } else {
                format!(
                    "{} · {}",
                    settings.profile.name(),
                    ["Anchor", "Motion", "Variation"][variant]
                )
            },
            notes,
            explanations,
        });
    }
    let mut warnings = analysis.warnings.clone();
    if candidates.iter().any(|candidate| {
        candidate.notes.windows(2).any(|pair| {
            pair[0].pitch == pair[1].pitch && (pair[0].start_beat - pair[1].start_beat).abs() < EPS
        })
    }) {
        warnings.push("Some same-lane hits land on the same grid point. Choose a finer subdivision to hear every measured pulse separately; hit count was retained".into());
    }
    Ok(RhythmPreview {
        signature: input_signature(project, settings),
        settings: settings.clone(),
        candidates,
        warnings,
    })
}
fn check_candidate<'a>(
    project: &Project,
    preview: &'a RhythmPreview,
    index: usize,
) -> Result<&'a RhythmCandidate, String> {
    let (source, analysis) = resolved(project, &preview.settings)?;
    if analysis
        .effective_hits()?
        .iter()
        .any(|h| h.class == DrumClass::Unknown)
    {
        return Err("Correct or mute Unknown rhythm hits before preview or Apply".into());
    }
    if preview.signature != input_signature(project, &preview.settings) {
        return Err("Rhythm sources, corrections or controls changed. Generate again".into());
    }
    let candidate = preview
        .candidates
        .get(index)
        .ok_or("Choose an available rhythm alternative")?;
    if candidate.notes.is_empty() || candidate.notes.len() > MAX_HITS {
        return Err("Rhythm alternative has an invalid hit count".into());
    }
    for n in &candidate.notes {
        if ![
            preview.settings.kick_note,
            preview.settings.snare_note,
            preview.settings.hat_note,
        ]
        .contains(&n.pitch)
            || !n.start_beat.is_finite()
            || n.start_beat < 0.0
            || !n.length_beats.is_finite()
            || n.length_beats <= 0.0
            || n.start_beat + n.length_beats > source.length_beats + EPS
            || !n.velocity.is_finite()
            || !(0.0..=1.0).contains(&n.velocity)
        {
            return Err("Rhythm alternative contains an invalid drum MIDI note".into());
        }
    }
    let hits = analysis.effective_hits()?;
    for lock in generation_locks(project, source, analysis) {
        let expected: Vec<_> = hits
            .iter()
            .filter(|h| hit_in_lock(h, &lock))
            .map(|h| {
                note(
                    &preview.settings,
                    h.class,
                    h.start_beat,
                    h.velocity,
                    source.length_beats,
                )
            })
            .collect();
        let actual: Vec<_> = candidate
            .notes
            .iter()
            .filter(|n| {
                n.start_beat >= lock.start_beat - EPS
                    && n.start_beat < lock.end_beat - EPS
                    && lock
                        .class
                        .is_none_or(|c| preview.settings.pitch(c) == Some(n.pitch))
            })
            .cloned()
            .collect();
        let mut expected = expected;
        expected.sort_by(|a, b| {
            a.start_beat
                .total_cmp(&b.start_beat)
                .then(a.pitch.cmp(&b.pitch))
        });
        if expected != actual {
            return Err("A protected rhythm lane/range was changed. Generate again".into());
        }
    }
    Ok(candidate)
}
fn rhythm_track(
    project: &Project,
    preview: &RhythmPreview,
    candidate: &RhythmCandidate,
    instrument: Option<Uuid>,
) -> Result<Track, String> {
    let (source, _) = resolved(project, &preview.settings)?;
    let mut track = Track::new(TrackKind::Midi);
    track.name = format!("Drums · {}", candidate.name);
    track.role = Some("drums".into());
    track.generated_part = Some(crate::export::GeneratedPartKind::Rhythm);
    if let Some(id) = instrument {
        let target = project
            .find_track(id)
            .filter(|t| t.kind == TrackKind::Midi && t.has_instrument())
            .ok_or("Choose an existing MIDI track with a loaded drum instrument")?;
        track.plugin = target.plugin.clone();
        track.native_instrument = target.native_instrument.clone();
        track.effects = target.effects.clone();
        track.gain = target.gain;
        track.pan = target.pan;
    }
    let mut clip = Clip::midi(
        &candidate.name,
        source.start_beat,
        source.length_beats,
        candidate.notes.clone(),
    );
    clip.source_clip = Some(source.id);
    track.clips.push(clip);
    Ok(track)
}
pub fn apply_candidate(
    project: &Project,
    preview: &RhythmPreview,
    index: usize,
    instrument: Option<Uuid>,
) -> Result<(Project, Uuid), String> {
    let candidate = check_candidate(project, preview, index)?;
    let track = rhythm_track(project, preview, candidate, instrument)?;
    let id = track.id;
    let mut next = project.clone();
    next.rhythm_settings = preview.settings.clone();
    next.tracks.push(track);
    next.validate()?;
    Ok((next, id))
}
pub fn preview_project(
    project: &Project,
    preview: &RhythmPreview,
    index: usize,
    instrument: Option<Uuid>,
) -> Result<Project, String> {
    let candidate = check_candidate(project, preview, index)?;
    let instrument =
        instrument.ok_or("Load Noctave Drums or a drum VST3 on a MIDI track to audition drums")?;
    let generated = rhythm_track(project, preview, candidate, Some(instrument))?;
    let mut isolated = project.clone();
    for original in &mut isolated.tracks {
        original.solo = false;
        original.armed = false;
        original.monitor = false;
        original.muted = original.id != instrument;
        if original.id == instrument {
            original.clips = generated.clips.clone();
            original.render_cache = None;
            original.idea_preview_owner = None;
        }
    }
    let source = project.find_clip(preview.settings.source.unwrap()).unwrap();
    isolated.loop_region = Some([source.start_beat, source.end_beat()]);
    isolated.rhythm_settings = preview.settings.clone();
    isolated.validate()?;
    Ok(isolated)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{PluginRef, SongSection};
    use crate::tempo::{TempoCurve, TempoPoint};
    fn wave(hits: &[(f64, DrumClass)], duration: f64) -> WaveData {
        wave_at_rate(hits, duration, 24_000)
    }
    fn wave_at_rate(hits: &[(f64, DrumClass)], duration: f64, rate: u32) -> WaveData {
        let mut samples = vec![[0.0; 2]; (duration * f64::from(rate)) as usize];
        for (time, class) in hits {
            for i in 0..(f64::from(rate) * 0.09) as usize {
                let t = i as f32 / rate as f32;
                let frequency = match class {
                    DrumClass::Kick => 90.0,
                    DrumClass::Snare => 1500.0,
                    DrumClass::Hat => 4700.0,
                    DrumClass::Unknown => 650.0,
                };
                let v = (std::f32::consts::TAU * frequency * t).sin() * (-t / 0.012).exp() * 0.65;
                let index = (time * f64::from(rate)) as usize + i;
                if let Some(s) = samples.get_mut(index) {
                    s[0] += v;
                    s[1] += v;
                }
            }
        }
        WaveData {
            samples,
            sample_rate: rate,
        }
    }
    fn bank() -> DrumCalibration {
        let mut bank = DrumCalibration::default();
        for class in DrumClass::ALL {
            let w = wave(
                &[(0.2, *class), (0.8, *class), (1.4, *class), (2.0, *class)],
                2.5,
            );
            let template = calibrate_cancellable(&w, *class, &bank, None).unwrap();
            bank.set_template(template).unwrap();
        }
        bank
    }
    fn fixture(classes: &[(f64, DrumClass)], duration: f64) -> (Project, Uuid, WaveData) {
        let mut project = Project::new();
        project.bpm = 120.0;
        project.drum_calibration = bank();
        let id = project.add_track(TrackKind::Idea);
        project.find_track_mut(id).unwrap().role = Some("Drums / beatbox".into());
        let clip = Clip {
            id: Uuid::new_v4(),
            name: "Performed rhythm".into(),
            start_beat: 2.0,
            length_beats: duration * 2.0,
            source_offset_beats: 0.0,
            locked: false,
            source_clip: None,
            audio_edit: Default::default(),
            warp_source: None,
            midi_controls: Vec::new(),
            content: ClipContent::Audio {
                path: "raw-rhythm.wav".into(),
                peaks: vec![],
                source_duration_seconds: duration,
            },
        };
        let source = clip.id;
        project.find_track_mut(id).unwrap().clips.push(clip);
        let w = wave(classes, duration);
        let analysis = analyze_cancellable(
            &project,
            project.find_clip(source).unwrap(),
            &w,
            &project.drum_calibration,
            None,
        )
        .unwrap();
        project.ensure_raw_idea(source).rhythm = Some(analysis);
        project.rhythm_settings.source = Some(source);
        (project, source, w)
    }
    #[test]
    fn calibration_uses_four_real_separated_sounds_and_rejects_invalid_or_similar_classes() {
        let mut b = DrumCalibration::default();
        let kick = wave(
            &[
                (0.2, DrumClass::Kick),
                (0.8, DrumClass::Kick),
                (1.4, DrumClass::Kick),
                (2.0, DrumClass::Kick),
            ],
            2.5,
        );
        let template = calibrate_cancellable(&kick, DrumClass::Kick, &b, None).unwrap();
        assert_eq!(template.sample_count, 4);
        b.set_template(template).unwrap();
        assert!(
            calibrate_cancellable(&kick, DrumClass::Snare, &b, None)
                .unwrap_err()
                .contains("similar")
        );
        assert!(
            calibrate_cancellable(
                &wave(
                    &[
                        (0.2, DrumClass::Kick),
                        (0.8, DrumClass::Kick),
                        (1.4, DrumClass::Kick)
                    ],
                    2.0
                ),
                DrumClass::Kick,
                &b,
                None
            )
            .is_err()
        );
        assert!(calibrate_cancellable(&wave(&[], 1.0), DrumClass::Kick, &b, None).is_err());
        let mut clipped = kick.clone();
        clipped.samples[300] = [1.0, 1.0];
        assert!(
            calibrate_cancellable(&clipped, DrumClass::Kick, &b, None)
                .unwrap_err()
                .contains("clipped")
        );
        let mut invalid = kick;
        invalid.samples[200] = [f32::NAN, 0.0];
        assert!(calibrate_cancellable(&invalid, DrumClass::Kick, &b, None).is_err());
    }
    #[test]
    fn calibrated_classification_retains_acoustic_evidence_and_unknowns() {
        let (project, source, w) = fixture(
            &[
                (0.2, DrumClass::Kick),
                (0.6, DrumClass::Snare),
                (1.0, DrumClass::Hat),
                (1.4, DrumClass::Unknown),
            ],
            2.0,
        );
        let analysis = project.raw_idea(source).unwrap().rhythm.as_ref().unwrap();
        assert_eq!(analysis.raw_hits.len(), 4);
        assert_eq!(
            analysis
                .raw_hits
                .iter()
                .map(|h| h.class)
                .collect::<Vec<_>>(),
            vec![
                DrumClass::Kick,
                DrumClass::Snare,
                DrumClass::Hat,
                DrumClass::Unknown
            ]
        );
        assert_eq!(
            analysis.audio_fingerprint,
            waveform_fingerprint(&w).unwrap()
        );
        assert!(
            analysis
                .raw_hits
                .iter()
                .all(|h| h.similarity.is_finite() && h.feature.centroid.is_finite())
        );
        assert!(
            generate(&project, &project.rhythm_settings)
                .unwrap_err()
                .contains("Unknown")
        );
        let mut next = project.clone();
        let analysis = next.raw_idea_mut(source).unwrap().rhythm.as_mut().unwrap();
        let original = analysis.raw_hits.clone();
        set_hit_correction(
            analysis,
            &HitCorrection {
                index: 3,
                class: Some(DrumClass::Snare),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(analysis.raw_hits, original);
        assert_eq!(
            generate(&next, &next.rhythm_settings).unwrap().candidates[0]
                .notes
                .len(),
            4
        );
    }
    #[test]
    fn continuous_noise_does_not_fabricate_a_kick_pattern() {
        let mut w = wave(&[], 2.0);
        let mut seed = Seed(7);
        for s in &mut w.samples {
            let v = (seed.unit() - 0.5) * 0.2;
            *s = [v, v];
        }
        assert!(acoustic_hits(&w, None).unwrap().is_empty());
    }
    #[test]
    fn clean_quiet_percussion_keeps_timing_class_and_relative_accents() {
        let (project, source, mut performed) = fixture(
            &[
                (0.2, DrumClass::Kick),
                (0.8, DrumClass::Snare),
                (1.4, DrumClass::Hat),
            ],
            2.0,
        );
        for (index, sample) in performed.samples.iter_mut().enumerate() {
            let seconds = index as f64 / f64::from(performed.sample_rate);
            let accent = if seconds < 0.7 {
                1.0
            } else if seconds < 1.3 {
                0.55
            } else {
                0.30
            };
            for value in sample {
                *value *= accent;
            }
        }
        let loud = analyze_cancellable(
            &project,
            project.find_clip(source).unwrap(),
            &performed,
            &project.drum_calibration,
            None,
        )
        .unwrap();
        let mut quiet = performed.clone();
        let mut noise = Seed(77);
        for sample in &mut quiet.samples {
            let background = (noise.unit() - 0.5) * 2e-5;
            for value in sample {
                *value = *value * (0.002 / 0.65) + background;
            }
        }
        let raw = quiet.samples.clone();
        let detected = analyze_cancellable(
            &project,
            project.find_clip(source).unwrap(),
            &quiet,
            &project.drum_calibration,
            None,
        )
        .unwrap();
        assert_eq!(quiet.samples, raw);
        assert_eq!(detected.raw_hits.len(), 3);
        assert_eq!(
            detected
                .raw_hits
                .iter()
                .map(|hit| hit.class)
                .collect::<Vec<_>>(),
            vec![DrumClass::Kick, DrumClass::Snare, DrumClass::Hat]
        );
        for (soft, strong) in detected.raw_hits.iter().zip(&loud.raw_hits) {
            assert!((soft.seconds - strong.seconds).abs() < 0.006);
            assert!((soft.velocity - strong.velocity).abs() < 0.04);
        }
        assert!(detected.raw_hits[0].velocity > detected.raw_hits[1].velocity);
        assert!(detected.raw_hits[1].velocity > detected.raw_hits[2].velocity);
    }
    #[test]
    fn rhythm_variations_keep_onsets_classes_and_accents_despite_dc_and_stereo_cancellation() {
        let expected = [
            DrumClass::Kick,
            DrumClass::Snare,
            DrumClass::Hat,
            DrumClass::Unknown,
        ];
        let times = [0.2, 0.7, 1.2, 1.7];
        let events: Vec<_> = times.into_iter().zip(expected).collect();
        let (project, source, _) = fixture(&events, 2.0);
        let clip = project.find_clip(source).unwrap();
        let baseline = analyze_cancellable(
            &project,
            clip,
            &wave(&events, 2.0),
            &project.drum_calibration,
            None,
        )
        .unwrap();
        // 32 synthetic capture variations. These cover preprocessing behavior,
        // not the accuracy of arbitrary human beatboxing or overlapping drums.
        for rate in [12_000, 24_000, 44_100, 96_000] {
            for gain in [1.0_f32, 0.003] {
                for layout in 0..4 {
                    let mut performed = wave_at_rate(&events, 2.0, rate);
                    let mut noise = Seed(319);
                    for sample in &mut performed.samples {
                        let value = sample[0] * gain + (noise.unit() - 0.5) * gain * 0.0001;
                        *sample = match layout {
                            0 => [value, value],
                            1 => [value + 0.2, value + 0.2],
                            2 => [value + 0.2, -value + 0.2],
                            _ => [0.2, value - 0.2],
                        };
                    }
                    let original = performed.samples.clone();
                    let result = analyze_cancellable(
                        &project,
                        clip,
                        &performed,
                        &project.drum_calibration,
                        None,
                    )
                    .unwrap();
                    let case = format!("rate={rate}, gain={gain}, layout={layout}");
                    assert_eq!(result.raw_hits.len(), 4, "{case}");
                    assert_eq!(
                        result
                            .raw_hits
                            .iter()
                            .map(|hit| hit.class)
                            .collect::<Vec<_>>(),
                        expected,
                        "{case}"
                    );
                    for ((hit, reference), time) in
                        result.raw_hits.iter().zip(&baseline.raw_hits).zip(times)
                    {
                        assert!(
                            (hit.seconds - time).abs() < 0.009,
                            "{case}: onset={}",
                            hit.seconds
                        );
                        assert!((hit.velocity - reference.velocity).abs() < 0.06, "{case}");
                    }
                    assert_eq!(
                        result.audio_fingerprint,
                        waveform_fingerprint(&performed).unwrap()
                    );
                    assert_eq!(performed.samples, original);
                }
            }
        }
    }
    #[test]
    fn rhythm_resampling_preserves_drum_passband_and_rejects_aliasing_energy() {
        for rate in [24_000, 44_100, 96_000] {
            for frequency in [90.0, 1500.0, 4700.0, 8000.0] {
                let wave = WaveData {
                    sample_rate: rate,
                    samples: (0..(f64::from(rate) * 0.25) as usize)
                        .map(|index| {
                            let value = (std::f64::consts::TAU * frequency * index as f64
                                / f64::from(rate))
                            .sin() as f32
                                * 0.5;
                            [value + 0.2, -value + 0.2]
                        })
                        .collect(),
                };
                let original = wave.samples.clone();
                let mono = mono_resampled(&wave, None).unwrap();
                // Exclude finite kernel boundaries from steady-state response.
                let interior = &mono[128..mono.len() - 128];
                let rms = (interior
                    .iter()
                    .map(|sample| f64::from(*sample).powi(2))
                    .sum::<f64>()
                    / interior.len() as f64)
                    .sqrt();
                let case = format!("rate={rate}, frequency={frequency}, rms={rms}");
                if frequency <= 4700.0 {
                    assert!((rms / (0.5 / 2.0_f64.sqrt()) - 1.0).abs() < 0.05, "{case}");
                } else {
                    assert!(
                        rms < 0.005,
                        "{case}: energy above target Nyquist must not alias into a drum feature"
                    );
                }
                let mean = interior
                    .iter()
                    .map(|sample| f64::from(*sample))
                    .sum::<f64>()
                    / interior.len() as f64;
                assert!(mean.abs() < 0.01, "{case}: capture DC must stay removed");
                assert_eq!(wave.samples, original);
            }
        }
    }
    #[test]
    fn dc_noise_and_constant_opposite_offsets_never_invent_rhythm() {
        let mut noise = Seed(552);
        for layout in 0..3 {
            let mut background = wave(&[], 1.0);
            for sample in &mut background.samples {
                let value = (noise.unit() - 0.5) * 0.00002;
                *sample = match layout {
                    0 => [0.2, -0.2],
                    1 => [value + 0.2, value - 0.2],
                    _ => [value + 0.2, -value + 0.2],
                };
            }
            assert!(
                acoustic_hits(&background, None).unwrap().is_empty(),
                "layout={layout}"
            );
        }
    }
    #[test]
    fn historical_rhythm_evidence_and_calibration_remain_saveable_but_require_refresh() {
        let (mut project, source, performed) = fixture(&[(0.2, DrumClass::Kick)], 1.0);
        let analysis = project
            .raw_idea_mut(source)
            .unwrap()
            .rhythm
            .as_mut()
            .unwrap();
        set_hit_correction(
            analysis,
            &HitCorrection {
                index: 0,
                velocity: Some(0.42),
                ..Default::default()
            },
        )
        .unwrap();
        set_lock(
            analysis,
            RhythmLock {
                class: Some(DrumClass::Kick),
                start_beat: 0.0,
                end_beat: 1.0,
            },
            true,
        )
        .unwrap();
        analysis.detector_version = 1;
        let old = analysis.clone();
        project.validate().unwrap();
        let restored: Project =
            serde_json::from_slice(&serde_json::to_vec(&project).unwrap()).unwrap();
        assert_eq!(
            restored.raw_idea(source).unwrap().rhythm.as_ref().unwrap(),
            &old
        );
        assert!(
            generate(&restored, &restored.rhythm_settings)
                .unwrap_err()
                .contains("stale")
        );

        let mut saved = serde_json::to_value(&project.drum_calibration).unwrap();
        for template in saved["templates"].as_array_mut().unwrap() {
            template.as_object_mut().unwrap().remove("detector_version");
        }
        let legacy: DrumCalibration = serde_json::from_value(saved).unwrap();
        legacy.validate().unwrap();
        assert!(!legacy.has(DrumClass::Kick));
        assert!(
            legacy
                .templates
                .iter()
                .all(|template| template.detector_version == 1)
        );
        let refreshed = analyze_cancellable(
            &project,
            project.find_clip(source).unwrap(),
            &performed,
            &legacy,
            None,
        )
        .unwrap();
        assert_eq!(refreshed.raw_hits[0].class, DrumClass::Unknown);
        assert!(
            refreshed
                .warnings
                .iter()
                .any(|warning| warning.contains("not used"))
        );
        assert_eq!(legacy.templates.len(), 3);
    }
    #[test]
    fn quiet_calibration_accepts_clean_onsets_and_rejects_its_background_alone() {
        let mut clean = wave(
            &[
                (0.2, DrumClass::Kick),
                (0.8, DrumClass::Kick),
                (1.4, DrumClass::Kick),
                (2.0, DrumClass::Kick),
            ],
            2.5,
        );
        let mut background = wave(&[], 2.5);
        let mut noise = Seed(912);
        for (sample, floor) in clean.samples.iter_mut().zip(&mut background.samples) {
            let v = (noise.unit() - 0.5) * 2e-5;
            *floor = [v, v];
            for value in sample {
                *value = *value * (0.002 / 0.65) + v;
            }
        }
        let template =
            calibrate_cancellable(&clean, DrumClass::Kick, &DrumCalibration::default(), None)
                .unwrap();
        assert_eq!(template.sample_count, 4);
        assert!(template.mean.low_energy > 0.8);
        assert!(acoustic_hits(&background, None).unwrap().is_empty());
        assert!(acoustic_hits(&wave(&[], 2.5), None).unwrap().is_empty());
        assert!(
            calibrate_cancellable(
                &background,
                DrumClass::Kick,
                &DrumCalibration::default(),
                None
            )
            .is_err()
        );
    }
    #[test]
    fn mixed_acoustic_transients_retain_ambiguity_instead_of_a_forced_drum_class() {
        let bank = bank();
        let mut mixed = wave(&[(0.2, DrumClass::Kick)], 1.0);
        let snare = wave(&[(0.2, DrumClass::Snare)], 1.0);
        for (a, b) in mixed.samples.iter_mut().zip(snare.samples) {
            for channel in 0..2 {
                a[channel] = (a[channel] + b[channel]) * 0.5;
            }
        }
        let hits = acoustic_hits(&mixed, None).unwrap();
        assert_eq!(hits.len(), 1);
        let (class, similarity, ambiguity) = classify(&hits[0].feature, &bank);
        assert_eq!(class, DrumClass::Unknown);
        assert!(similarity > 0.0);
        assert!(ambiguity > 0.4);
    }
    #[test]
    fn rapid_pulses_group_count_correction_preserves_original_evidence() {
        let (mut project, source, _) = fixture(
            &[
                (0.2, DrumClass::Kick),
                (0.26, DrumClass::Kick),
                (0.32, DrumClass::Kick),
                (0.38, DrumClass::Kick),
                (0.55, DrumClass::Snare),
            ],
            1.0,
        );
        let analysis = project
            .raw_idea_mut(source)
            .unwrap()
            .rhythm
            .as_mut()
            .unwrap();
        assert_eq!(analysis.raw_hits.len(), 5);
        assert_eq!(analysis.raw_bursts.len(), 1);
        assert_eq!(analysis.raw_bursts[0].raw_count, 4);
        let raw = analysis.raw_hits.clone();
        let groups = analysis.raw_bursts.clone();
        set_burst_count(analysis, 0, 6).unwrap();
        assert_eq!(analysis.raw_hits, raw);
        assert_eq!(analysis.raw_bursts, groups);
        assert_eq!(analysis.effective_hits().unwrap().len(), 7);
        assert!(set_burst_count(analysis, 0, 33).is_err());
        let preview = generate(&project, &project.rhythm_settings).unwrap();
        assert_eq!(
            preview.candidates[0]
                .notes
                .iter()
                .filter(|n| n.pitch == 36)
                .count(),
            6
        );
    }
    #[test]
    fn every_acoustic_second_is_mapped_through_variable_tempo() {
        let (mut project, source, w) = fixture(
            &[
                (0.2, DrumClass::Kick),
                (0.8, DrumClass::Snare),
                (1.5, DrumClass::Hat),
            ],
            2.0,
        );
        project.tempo_map = vec![
            TempoPoint::new(0.0, 120.0, TempoCurve::Step),
            TempoPoint::new(3.0, 60.0, TempoCurve::Step),
        ];
        project.find_clip_mut(source).unwrap().length_beats = 3.0;
        let a = analyze_cancellable(
            &project,
            project.find_clip(source).unwrap(),
            &w,
            &project.drum_calibration,
            None,
        )
        .unwrap();
        for h in &a.raw_hits {
            assert!((h.start_beat - (project.advance_beats(2.0, h.seconds) - 2.0)).abs() < EPS);
        }
        assert!((a.raw_hits[2].start_beat - a.raw_hits[2].seconds * 2.0).abs() > 0.5);
    }
    #[test]
    fn literal_is_exact_and_quantization_changes_timing_only() {
        let (project, source, _) = fixture(
            &[
                (0.17, DrumClass::Kick),
                (0.63, DrumClass::Snare),
                (1.12, DrumClass::Hat),
            ],
            2.0,
        );
        let hits = project
            .raw_idea(source)
            .unwrap()
            .rhythm
            .as_ref()
            .unwrap()
            .effective_hits()
            .unwrap();
        let literal = generate(&project, &project.rhythm_settings).unwrap();
        for (n, h) in literal.candidates[0].notes.iter().zip(&hits) {
            assert_eq!(n.start_beat, h.start_beat);
            assert_eq!(n.velocity, h.velocity);
        }
        let mut settings = project.rhythm_settings.clone();
        settings.mode = RhythmMode::Quantized;
        settings.humanize = 1.0;
        settings.chaos = 1.0;
        let quantized = generate(&project, &settings).unwrap();
        assert_eq!(quantized.candidates[0].notes.len(), hits.len());
        assert_ne!(quantized.candidates[0].notes, literal.candidates[0].notes);
        for (n, h) in quantized.candidates[0].notes.iter().zip(hits) {
            assert_eq!(n.velocity, h.velocity);
            assert_eq!(n.pitch, settings.pitch(h.class).unwrap());
            assert!((n.start_beat / 0.25 - (n.start_beat / 0.25).round()).abs() < EPS);
        }
    }
    #[test]
    fn lane_range_and_section_locks_protect_hits_and_empty_rest_spans() {
        let (mut project, source, _) = fixture(
            &[
                (0.2, DrumClass::Kick),
                (0.7, DrumClass::Snare),
                (1.4, DrumClass::Hat),
            ],
            2.0,
        );
        let a = project
            .raw_idea_mut(source)
            .unwrap()
            .rhythm
            .as_mut()
            .unwrap();
        set_lock(
            a,
            RhythmLock {
                class: Some(DrumClass::Kick),
                start_beat: 0.0,
                end_beat: 4.0,
            },
            true,
        )
        .unwrap();
        let original = a.raw_hits.clone();
        assert!(
            set_hit_correction(
                a,
                &HitCorrection {
                    index: 0,
                    start_beat: Some(0.8),
                    ..Default::default()
                }
            )
            .is_err()
        );
        assert!(
            set_hit_correction(
                a,
                &HitCorrection {
                    index: 1,
                    class: Some(DrumClass::Kick),
                    ..Default::default()
                }
            )
            .is_err()
        );
        assert_eq!(a.raw_hits, original);
        let mut section = SongSection::new("Protected rest", 4.0, 1.5);
        section.locked = true;
        project.sections.push(section);
        let mut settings = project.rhythm_settings.clone();
        settings.mode = RhythmMode::StyleTransform;
        settings.profile = RhythmProfile::Breakcore;
        settings.strength = 1.0;
        settings.chaos = 1.0;
        let preview = generate(&project, &settings).unwrap();
        for c in &preview.candidates {
            assert_eq!(c.notes.iter().filter(|n| n.pitch == 36).count(), 1);
            assert_eq!(
                c.notes.iter().find(|n| n.pitch == 36).unwrap().start_beat,
                original[0].start_beat
            );
            assert_eq!(
                c.notes
                    .iter()
                    .filter(|n| n.start_beat >= 2.0 && n.start_beat < 3.5)
                    .count(),
                1
            );
        }
        let mut forged = preview;
        forged.candidates[0]
            .notes
            .push(note(&settings, DrumClass::Kick, 3.7, 0.8, 4.0));
        assert!(apply_candidate(&project, &forged, 0, None).is_err());
    }
    #[test]
    fn whole_idea_lock_prevents_style_changes_and_candidate_tampering() {
        let (mut project, source, _) =
            fixture(&[(0.23, DrumClass::Kick), (0.61, DrumClass::Snare)], 2.0);
        project.raw_idea_mut(source).unwrap().settings.locked = true;
        let mut settings = project.rhythm_settings.clone();
        settings.mode = RhythmMode::StyleTransform;
        settings.profile = RhythmProfile::Breakcore;
        settings.strength = 1.0;
        settings.humanize = 1.0;
        let preview = generate(&project, &settings).unwrap();
        let literal = generate(&project, &project.rhythm_settings).unwrap();
        for c in &preview.candidates {
            assert_eq!(c.notes, literal.candidates[0].notes);
        }
        let mut forged = preview;
        forged.candidates[0].notes[0].velocity = 0.1;
        assert!(apply_candidate(&project, &forged, 0, None).is_err());
    }
    #[test]
    fn seeded_profiles_develop_real_patterns_with_a_conservative_skeleton() {
        let (project, _, _) = fixture(&[(0.2, DrumClass::Kick), (1.5, DrumClass::Snare)], 8.0);
        let mut settings = project.rhythm_settings.clone();
        settings.mode = RhythmMode::StyleTransform;
        settings.strength = 1.0;
        settings.humanize = 0.0;
        settings.profile = RhythmProfile::DrumAndBass;
        let first = generate(&project, &settings).unwrap();
        assert_eq!(first.candidates.len(), 3);
        assert!(first.candidates[0].notes.len() > 2);
        assert_eq!(
            first.candidates[0].notes,
            generate(&project, &settings).unwrap().candidates[0].notes
        );
        settings.seed += 1;
        assert_ne!(
            first.candidates[0].notes,
            generate(&project, &settings).unwrap().candidates[0].notes
        );
        settings.profile = RhythmProfile::Breakcore;
        assert_ne!(
            first.candidates[0].notes,
            generate(&project, &settings).unwrap().candidates[0].notes
        );
        settings.strength = 0.2;
        for c in generate(&project, &settings).unwrap().candidates {
            assert_eq!(c.notes.len(), 2);
        }
    }
    #[test]
    fn section_drum_activity_controls_each_section_without_overwriting_performed_hits() {
        let (mut project, _, _) = fixture(&[(0.2, DrumClass::Kick), (2.8, DrumClass::Snare)], 8.0);
        let mut quiet = SongSection::new("Quiet", 2.0, 8.0);
        quiet.design.drum_activity = 0.0;
        let mut active = SongSection::new("Active", 10.0, 8.0);
        active.design.drum_activity = 1.0;
        active.design.energy = 1.0;
        project.sections = vec![quiet, active];
        let mut settings = project.rhythm_settings.clone();
        settings.mode = RhythmMode::StyleTransform;
        settings.profile = RhythmProfile::ModernMetal;
        settings.strength = 1.0;
        settings.humanize = 0.0;
        let preview = generate(&project, &settings).unwrap();
        for candidate in &preview.candidates {
            assert_eq!(
                candidate
                    .notes
                    .iter()
                    .filter(|note| note.start_beat < 8.0)
                    .count(),
                2
            );
            assert!(
                candidate
                    .notes
                    .iter()
                    .filter(|note| note.start_beat >= 8.0)
                    .count()
                    > 8
            );
        }
    }
    #[test]
    fn rhythm_audition_on_dedicated_idea_preview_preserves_saved_ownership() {
        let (mut project, source, _) =
            fixture(&[(0.2, DrumClass::Kick), (0.7, DrumClass::Snare)], 2.0);
        let owner = project
            .tracks
            .iter()
            .find(|track| track.clips.iter().any(|clip| clip.id == source))
            .unwrap()
            .id;
        let target = project.add_track(TrackKind::Midi);
        let track = project.find_track_mut(target).unwrap();
        track.plugin = Some(PluginRef {
            path: "drums.vst3".into(),
            class_id: "00000000000000000000000000000001".into(),
            name: "Drums".into(),
            state: vec![3, 5, 8],
            parameters: Default::default(),
        });
        track.idea_preview_owner = Some(owner);
        project.rhythm_settings.target = Some(target);
        project.validate().unwrap();
        let before = serde_json::to_vec(&project).unwrap();
        let preview = generate(&project, &project.rhythm_settings).unwrap();
        let isolated = preview_project(&project, &preview, 0, Some(target)).unwrap();
        isolated.validate().unwrap();
        assert!(
            isolated
                .find_track(target)
                .unwrap()
                .idea_preview_owner
                .is_none()
        );
        assert!(
            !isolated.find_track(target).unwrap().clips[0]
                .effective_notes()
                .is_empty()
        );
        assert_eq!(
            isolated
                .find_track(target)
                .unwrap()
                .plugin
                .as_ref()
                .unwrap()
                .state,
            vec![3, 5, 8]
        );
        assert_eq!(serde_json::to_vec(&project).unwrap(), before);
    }

    #[test]
    fn apply_and_preview_preserve_original_tracks_plugin_state_effects_and_sources() {
        let (mut project, source, _) =
            fixture(&[(0.2, DrumClass::Kick), (0.7, DrumClass::Snare)], 2.0);
        let instrument = project.add_track(TrackKind::Midi);
        project.find_track_mut(instrument).unwrap().plugin = Some(PluginRef {
            path: "drums.vst3".into(),
            class_id: "00000000000000000000000000000001".into(),
            name: "Drums".into(),
            state: vec![3, 5, 8],
            parameters: Default::default(),
        });
        project.rhythm_settings.target = Some(instrument);
        let original = serde_json::to_vec(&project).unwrap();
        let preview = generate(&project, &project.rhythm_settings).unwrap();
        let (next, id) = apply_candidate(&project, &preview, 0, Some(instrument)).unwrap();
        assert_eq!(serde_json::to_vec(&project).unwrap(), original);
        assert_eq!(next.find_track(id).unwrap().role.as_deref(), Some("drums"));
        assert_eq!(
            next.find_track(id).unwrap().clips[0].source_clip,
            Some(source)
        );
        assert_eq!(next.tracks.len(), project.tracks.len() + 1);
        let isolated = preview_project(&project, &preview, 0, Some(instrument)).unwrap();
        assert_eq!(
            isolated.tracks.iter().map(|t| t.id).collect::<Vec<_>>(),
            project.tracks.iter().map(|t| t.id).collect::<Vec<_>>()
        );
        assert_eq!(
            isolated
                .find_track(instrument)
                .unwrap()
                .plugin
                .as_ref()
                .unwrap()
                .state,
            vec![3, 5, 8]
        );
        assert!(
            isolated
                .tracks
                .iter()
                .all(|t| t.muted == (t.id != instrument))
        );
        assert_eq!(
            isolated.find_clip(source).unwrap().name,
            project.find_clip(source).unwrap().name
        );
    }
    #[test]
    fn stale_source_calibration_or_corrections_are_rejected() {
        let (mut project, source, _) = fixture(&[(0.2, DrumClass::Kick)], 1.0);
        let preview = generate(&project, &project.rhythm_settings).unwrap();
        project.find_clip_mut(source).unwrap().source_offset_beats = 0.2;
        assert!(generate(&project, &project.rhythm_settings).is_err());
        assert!(apply_candidate(&project, &preview, 0, None).is_err());
        project.find_clip_mut(source).unwrap().source_offset_beats = 0.0;
        project.drum_calibration.templates.pop();
        assert!(generate(&project, &project.rhythm_settings).is_err());
    }
    #[test]
    fn cancellation_limits_and_legacy_defaults_are_explicit() {
        let cancel = AtomicBool::new(true);
        let w = wave(&[(0.2, DrumClass::Kick)], 1.0);
        assert!(
            calibrate_cancellable(
                &w,
                DrumClass::Kick,
                &DrumCalibration::default(),
                Some(&cancel)
            )
            .unwrap_err()
            .contains("cancelled")
        );
        let settings: RhythmSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(settings, RhythmSettings::default());
        let calibration: DrumCalibration = serde_json::from_str("{}").unwrap();
        assert!(calibration.templates.is_empty());
        let mut invalid = settings;
        invalid.swing = f32::NAN;
        assert!(invalid.validate().is_err());
        let over = WaveData {
            sample_rate: 8_000,
            samples: vec![[0.0; 2]; 8_000 * 121],
        };
        assert!(waveform_fingerprint(&over).is_err());
    }
}
