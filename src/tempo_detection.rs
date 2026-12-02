//! Constant-tempo suggestions for the visible part of an audio clip.
use crate::clip_audio::AudioClipEdit;
use crate::model::{ClipContent, Project, WaveData, load_wave_window};
use crate::reference_audition::SampleAudition;
use crate::tempo::{TempoTimeline, validate_bpm};
use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};
use uuid::Uuid;

const ANALYSIS_SECONDS: f64 = 45.0;
const PREVIEW_SECONDS: f64 = 16.0;
const ALIGN_EPSILON: f64 = 1e-7;

#[derive(Clone, Debug)]
pub struct TempoSource {
    project: Uuid,
    path: String,
    offset_seconds: f64,
    edit: AudioClipEdit,
    pub clip: Uuid,
    pub duration_seconds: f64,
    pub meter: [u8; 2],
}

#[derive(Clone, Copy, Debug)]
pub struct TempoCandidate {
    pub bpm: f64,
    pub downbeat_seconds: f64,
}

#[derive(Debug)]
pub struct TempoAnalysis {
    pub candidates: Vec<TempoCandidate>,
    pub weak_pulse: bool,
    pub first_attack_seconds: f64,
    pub seconds: f64,
    pub peaks: Vec<f32>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TempoGrid {
    pub bpm: f64,
    pub downbeat_seconds: f64,
    pub bar: Option<u32>,
    pub set_project_tempo: bool,
}

impl TempoSource {
    pub fn from_clip(project: &Project, id: Uuid) -> Result<Self, String> {
        let clip = project.find_clip(id).ok_or("Select an audio clip first")?;
        let ClipContent::Audio {
            path,
            source_duration_seconds,
            ..
        } = &clip.content
        else {
            return Err("Tempo detection requires an audio clip".into());
        };
        let [start, end] = project.clip_audio_span(clip);
        let duration_seconds = end.min(*source_duration_seconds) - start;
        if !start.is_finite() || !duration_seconds.is_finite() || duration_seconds <= 0.0 {
            return Err("The selected clip has no visible source audio".into());
        }
        Ok(Self {
            project: project.id,
            path: path.clone(),
            offset_seconds: start,
            edit: clip.audio_edit,
            clip: id,
            duration_seconds,
            meter: project.time_signature,
        })
    }

    pub fn matches(&self, project: &Project) -> bool {
        Self::from_clip(project, self.clip).is_ok_and(|current| {
            self.project == current.project
                && self.path == current.path
                && self.meter == current.meter
                && self.edit == current.edit
                && (self.offset_seconds - current.offset_seconds).abs() < ALIGN_EPSILON
                && (self.duration_seconds - current.duration_seconds).abs() < ALIGN_EPSILON
        })
    }

    fn load(&self, directory: &Path, start: f64, seconds: f64) -> Result<WaveData, String> {
        let path = Project::resolve_audio_path(&self.path, directory);
        let reader = hound::WavReader::open(&path)
            .map_err(|error| format!("Cannot open the tempo source: {error}"))?;
        if !(8_000..=192_000).contains(&reader.spec().sample_rate) {
            return Err("Tempo detection supports WAV sample rates from 8 to 192 kHz".into());
        }
        drop(reader);
        let wave = load_wave_window(&path, Some((self.offset_seconds + start, seconds)))?;
        if wave.samples.is_empty() {
            return Err("The tempo source contains no readable samples".into());
        }
        Ok(wave)
    }

    pub fn analyze(
        &self,
        directory: &Path,
        cancelled: &AtomicBool,
    ) -> Result<TempoAnalysis, String> {
        check_cancel(cancelled)?;
        let wave = self.load(directory, 0.0, self.duration_seconds.min(ANALYSIS_SECONDS))?;
        analyze_wave(&wave, self.meter, cancelled)
    }

    pub fn preview(
        &self,
        directory: &Path,
        grid: TempoGrid,
        rate: u32,
        cancelled: &AtomicBool,
    ) -> Result<SampleAudition, String> {
        self.validate_grid(grid)?;
        if !(8_000..=192_000).contains(&rate) {
            return Err("Open an audio output with a sample rate from 8 to 192 kHz".into());
        }
        check_cancel(cancelled)?;
        let (start, seconds) = self.preview_window(grid);
        let wave = self.load(directory, start, seconds)?;
        check_cancel(cancelled)?;
        let mut samples =
            crate::mix_assistant::resample_stereo(&wave.samples, wave.sample_rate, rate);
        check_cancel(cancelled)?;
        let gain = self.edit.gain();
        let mut peak = 0.0_f32;
        for (index, frame) in samples.iter_mut().enumerate() {
            let source_time = self.offset_seconds + start + index as f64 / f64::from(rate);
            let gain = f64::from(gain * self.edit.envelope(source_time));
            *frame = frame.map(|sample| (f64::from(sample) * gain).clamp(-16.0, 16.0) as f32);
            peak = peak.max(frame[0].abs()).max(frame[1].abs());
        }
        let attenuation = 0.77 / peak.max(0.77);
        for frame in &mut samples {
            *frame = frame.map(|sample| sample * attenuation);
        }
        mix_click(
            &mut samples,
            rate,
            grid.downbeat_seconds - start,
            beat_seconds(grid.bpm, self.meter),
            self.meter[0].max(1),
            (peak * attenuation * 0.40).clamp(0.045, 0.17),
        );
        SampleAudition::single(samples, rate)
    }

    fn preview_window(&self, grid: TempoGrid) -> (f64, f64) {
        let seconds = self.duration_seconds.min(PREVIEW_SECONDS);
        let start = (grid.downbeat_seconds - 1.0).clamp(0.0, self.duration_seconds - seconds);
        (start, seconds)
    }

    fn validate_grid(&self, grid: TempoGrid) -> Result<(), String> {
        validate_bpm(grid.bpm)?;
        if !(0.0..self.duration_seconds).contains(&grid.downbeat_seconds) {
            return Err("Place the downbeat inside the visible audio clip".into());
        }
        Ok(())
    }

    /// Returns the destination bar and clip start in musical beats.
    pub fn placement(&self, project: &Project, grid: TempoGrid) -> Result<(u32, f64), String> {
        self.validate_grid(grid)?;
        if !self.matches(project) {
            return Err("The source or time signature changed. Analyze the clip again.".into());
        }
        let clip = project
            .find_clip(self.clip)
            .ok_or("The audio clip was removed")?;
        let timing = if grid.set_project_tempo {
            TempoTimeline::new(grid.bpm, &[])?
        } else {
            project.tempo_timeline()
        };
        let beats_per_bar = project.beats_per_bar();
        let pickup = (grid.downbeat_seconds - ALIGN_EPSILON).max(0.0);
        let first_possible = (timing.beat_at_seconds(pickup) / beats_per_bar).ceil() as u32;
        let current_downbeat = timing.advance_beats(clip.start_beat, grid.downbeat_seconds);
        let nearest = (current_downbeat / beats_per_bar).round() as u32;
        let bar = grid
            .bar
            .unwrap_or_else(|| nearest.max(first_possible).saturating_add(1));
        let bar_beat = f64::from(bar.checked_sub(1).ok_or("Bars start at 1")?) * beats_per_bar;
        let start_seconds = timing.seconds_at_beat(bar_beat) - grid.downbeat_seconds;
        if start_seconds < -ALIGN_EPSILON {
            return Err("Choose a later bar to keep the audio before the downbeat".into());
        }
        Ok((bar, timing.beat_at_seconds(start_seconds.max(0.0))))
    }

    pub fn apply(&self, project: &Project, grid: TempoGrid) -> Result<Project, String> {
        let (_, start_beat) = self.placement(project, grid)?;
        let original = project
            .find_clip(self.clip)
            .ok_or("The audio clip was removed")?;
        if original.locked {
            return Err("Unlock the clip to move it to the downbeat".into());
        }
        let seconds = project.seconds_between(original.start_beat, original.end_beat());
        let mut candidate = project.clone();
        if grid.set_project_tempo {
            candidate.set_constant_tempo(grid.bpm)?;
        }
        let length_beats = candidate.advance_beats(start_beat, seconds) - start_beat;
        let clip = candidate
            .find_clip_mut(self.clip)
            .ok_or("The audio clip was removed")?;
        clip.start_beat = start_beat;
        clip.length_beats = length_beats;
        candidate.validate()?;
        Ok(candidate)
    }
}

fn check_cancel(cancelled: &AtomicBool) -> Result<(), String> {
    if cancelled.load(Ordering::Relaxed) {
        return Err("Tempo operation cancelled".into());
    }
    Ok(())
}

fn beat_seconds(bpm: f64, meter: [u8; 2]) -> f64 {
    60.0 / bpm * 4.0 / f64::from(meter[1].max(1))
}

fn mix_click(
    samples: &mut [[f32; 2]],
    rate: u32,
    downbeat: f64,
    period: f64,
    beats_per_bar: u8,
    level: f32,
) {
    let rate = f64::from(rate);
    let first_beat = (-downbeat / period).ceil() as i64;
    let count = (samples.len() as f64 / rate / period).ceil() as i64 + 1;
    let click_frames = (0.024 * rate).round() as usize;
    for beat in first_beat..first_beat + count {
        let onset = ((downbeat + beat as f64 * period) * rate).round().max(0.0) as usize;
        if onset >= samples.len() {
            break;
        }
        let accent = beat.rem_euclid(i64::from(beats_per_bar)) == 0;
        let frequency = if accent { 1_550.0 } else { 990.0 };
        let gain = if accent { level } else { level * 0.68 };
        for (i, frame) in samples[onset..].iter_mut().take(click_frames).enumerate() {
            let elapsed = i as f64 / rate;
            let envelope =
                (elapsed / 0.001).min(1.0) * (1.0 - i as f64 / click_frames as f64).powi(3);
            let click =
                gain * (std::f64::consts::TAU * frequency * elapsed).sin() as f32 * envelope as f32;
            frame[0] += click;
            frame[1] += click;
        }
    }
}

#[derive(Clone, Copy)]
struct Onset {
    seconds: f64,
    strength: f64,
}

fn analyze_wave(
    wave: &WaveData,
    meter: [u8; 2],
    cancelled: &AtomicBool,
) -> Result<TempoAnalysis, String> {
    let (novelty, hop_seconds) = onset_envelope(wave, cancelled)?;
    let seconds = wave.duration_seconds();
    let onsets = find_onsets(&novelty, hop_seconds);
    let strongest = onsets
        .iter()
        .map(|onset| onset.strength)
        .fold(0.0, f64::max);
    let first_attack_seconds = onsets
        .iter()
        .find(|onset| onset.strength >= 0.22 * strongest)
        .map_or(0.0, |onset| {
            if onset.seconds < 0.018 {
                0.0
            } else {
                onset.seconds
            }
        });
    let scored = estimate_periods(&novelty, &onsets, hop_seconds, seconds, meter, cancelled)?;
    let weak_pulse = scored
        .first()
        .is_none_or(|estimate| estimate.periodicity < 0.20);
    let candidates = scored
        .into_iter()
        .map(|estimate| TempoCandidate {
            bpm: (60.0 * beat_seconds(60.0, meter) / estimate.period * 10.0).round() / 10.0,
            downbeat_seconds: suggest_downbeat(&onsets, estimate, meter[0], seconds, hop_seconds),
        })
        .collect();
    Ok(TempoAnalysis {
        candidates,
        weak_pulse,
        first_attack_seconds,
        seconds,
        peaks: wave.peaks(420),
    })
}

// Separate energy bands respond to new notes even when an earlier note still
// rings. Taking energy before summing channels also handles opposite polarity.
fn onset_envelope(wave: &WaveData, cancelled: &AtomicBool) -> Result<(Vec<f64>, f64), String> {
    let rate = f64::from(wave.sample_rate);
    let hop = (rate * 0.005).round().max(1.0) as usize;
    let alphas =
        [45.0, 220.0, 850.0, 3_200.0].map(|hz| 1.0 - (-std::f64::consts::TAU * hz / rate).exp());
    let mut states = [[0.0_f64; 4]; 2];
    let mut levels = Vec::with_capacity(wave.samples.len().div_ceil(hop));
    for (i, chunk) in wave.samples.chunks(hop).enumerate() {
        if i % 64 == 0 {
            check_cancel(cancelled)?;
        }
        let mut power = [0.0; 4];
        for frame in chunk {
            for (state, &sample) in states.iter_mut().zip(frame) {
                let sample = f64::from(sample);
                for (value, alpha) in state.iter_mut().zip(alphas) {
                    *value += alpha * (sample - *value);
                }
                let bands = [
                    state[1] - state[0],
                    state[2] - state[1],
                    state[3] - state[2],
                    sample - state[3],
                ];
                for (sum, sample) in power.iter_mut().zip(bands) {
                    *sum += sample * sample;
                }
            }
        }
        levels.push(power.map(|value| (value / (2 * chunk.len()) as f64).sqrt()));
    }
    if levels.is_empty() {
        return Ok((Vec::new(), hop as f64 / rate));
    }
    let scales: [f64; 4] = std::array::from_fn(|band| {
        let mut values: Vec<_> = levels.iter().map(|frame| frame[band]).collect();
        let index = values.len() * 9 / 10;
        let (_, p90, _) = values.select_nth_unstable_by(index, f64::total_cmp);
        (*p90 * 0.12).max(1e-6)
    });
    for frame in &mut levels {
        for (level, scale) in frame.iter_mut().zip(scales) {
            *level = (*level / scale).ln_1p();
        }
    }
    let flux: Vec<_> = (0..levels.len())
        .map(|i| {
            let after = &levels[(i + 1).min(levels.len() - 1)];
            let before = i.checked_sub(2).map_or(&[0.0; 4], |j| &levels[j]);
            [1.0, 0.85, 0.7, 0.6]
                .iter()
                .enumerate()
                .map(|(band, weight)| {
                    let now = (levels[i][band] + after[band]) * 0.5;
                    (now - before[band]).max(0.0) * weight
                })
                .sum::<f64>()
        })
        .collect();
    let novelty = (0..flux.len())
        .map(|i| {
            let neighborhood = &flux[i.saturating_sub(15)..(i + 16).min(flux.len())];
            (flux[i] - 0.75 * neighborhood.iter().sum::<f64>() / neighborhood.len() as f64).max(0.0)
        })
        .collect();
    Ok((novelty, hop as f64 / rate))
}

fn find_onsets(novelty: &[f64], hop_seconds: f64) -> Vec<Onset> {
    let radius = (0.032 / hop_seconds).round() as usize;
    let mut onsets: Vec<_> = novelty
        .iter()
        .enumerate()
        .filter_map(|(i, &strength)| {
            if strength < 0.015 {
                return None;
            }
            let start = i.saturating_sub(radius);
            let end = (i + radius + 1).min(novelty.len());
            let strongest_here =
                (start..end).all(|j| novelty[j] < strength || (novelty[j] == strength && j >= i));
            let offset = if i > 0 && i + 1 < novelty.len() {
                peak_offset(novelty[i - 1], strength, novelty[i + 1])
            } else {
                0.0
            };
            strongest_here.then_some(Onset {
                seconds: (i as f64 + offset) * hop_seconds,
                strength,
            })
        })
        .collect();
    if !onsets.is_empty() {
        let mut strengths: Vec<_> = onsets.iter().map(|onset| onset.strength).collect();
        let peak = strengths.iter().copied().fold(0.0, f64::max);
        let p90 = strengths.len() * 9 / 10;
        let (_, typical_peak, _) = strengths.select_nth_unstable_by(p90, f64::total_cmp);
        // A single loud attack must not suppress the rest of a quiet rhythmic part.
        let threshold = (*typical_peak * 0.085).max(peak * 0.025).max(0.015);
        onsets.retain(|onset| onset.strength >= threshold);
    }
    onsets
}

fn peak_offset(left: f64, center: f64, right: f64) -> f64 {
    let curvature = left - 2.0 * center + right;
    if curvature < -f64::EPSILON {
        (0.5 * (left - right) / curvature).clamp(-0.5, 0.5)
    } else {
        0.0
    }
}

#[derive(Clone, Copy)]
struct PeriodEstimate {
    period: f64,
    phase: f64,
    periodicity: f64,
    rank: f64,
}

fn estimate_periods(
    novelty: &[f64],
    onsets: &[Onset],
    hop: f64,
    seconds: f64,
    meter: [u8; 2],
    cancelled: &AtomicBool,
) -> Result<Vec<PeriodEstimate>, String> {
    if seconds < 1.25 || onsets.len() < 3 {
        return Ok(Vec::new());
    }
    let smooth: Vec<_> = (0..novelty.len())
        .map(|i| {
            let n = &novelty[i.saturating_sub(3)..(i + 4).min(novelty.len())];
            n.iter().sum::<f64>() / n.len() as f64
        })
        .collect();
    let mean = smooth.iter().sum::<f64>() / smooth.len() as f64;
    let signal: Vec<_> = smooth.iter().map(|value| value - mean).collect();
    let energy_prefix: Vec<_> = std::iter::once(0.0)
        .chain(signal.iter().scan(0.0, |sum, sample| {
            *sum += sample * sample;
            Some(*sum)
        }))
        .collect();
    let energy = energy_prefix[signal.len()];
    if energy < 1e-9 {
        return Ok(Vec::new());
    }
    let min_period = beat_seconds(265.0, meter);
    let max_period = beat_seconds(43.0, meter).min(seconds / 1.8);
    if max_period < min_period {
        return Ok(Vec::new());
    }
    let min_lag = (min_period / hop).floor().max(1.0) as usize;
    let max_lag = (max_period / hop).ceil() as usize;
    let mut correlations = vec![0.0; 3 * (max_lag + 1) + 1];
    for (lag, correlation) in correlations.iter_mut().enumerate().skip(1) {
        if lag % 32 == 0 {
            check_cancel(cancelled)?;
        }
        if lag < signal.len() {
            let overlap = signal.len() - lag;
            let overlap_energy = (energy_prefix[overlap] * (energy - energy_prefix[lag])).sqrt();
            if overlap_energy > 1e-9 {
                let dot = signal[..overlap].iter().zip(&signal[lag..]).map(|(a, b)| a * b).sum::<f64>();
                *correlation = dot / overlap_energy * (overlap as f64 / signal.len() as f64).sqrt();
            }
        }
    }
    let score = |lag: usize| {
        0.54 * correlations[lag] + 0.30 * correlations[2 * lag] + 0.16 * correlations[3 * lag]
    };
    let mut peaks = Vec::new();
    let onset_strength = onsets.iter().map(|onset| onset.strength).sum::<f64>();
    for lag in min_lag..=max_lag {
        let value = score(lag);
        let left = score(lag - 1);
        let right = score(lag + 1);
        if value >= 0.085 && value >= left && value > right {
            let period = (lag as f64 + peak_offset(left, value, right)) * hop;
            if period < min_period - hop * 0.5 || period > max_period + hop * 0.5 {
                continue;
            }
            let period = period.clamp(min_period, max_period);
            let (phase, _) = pulse_phase(onsets, period, hop);
            let period = fit_pulse_period(onsets, period, phase, hop).clamp(min_period, max_period);
            let bpm = beat_seconds(60.0, meter) * 60.0 / period;
            // A gentle musical-tempo prior breaks ties without hiding secondary metrical levels.
            let preference = 0.88 + 0.12 * (-0.5 * ((bpm / 120.0).log2() / 0.8).powi(2)).exp();
            let (phase, support, occupancy) = pulse_support(onsets, period, hop);
            // Half-time can correlate even more strongly on accented riffs.
            // Reward a pulse that also accounts for attacks between those accents.
            let coverage = (support / onset_strength).clamp(0.0, 1.0);
            peaks.push(PeriodEstimate {
                period,
                phase,
                periodicity: value,
                rank: value * preference * (0.55 + 0.45 * coverage) * (0.75 + 0.25 * occupancy),
            });
        }
    }
    peaks.sort_by(|a, b| b.rank.total_cmp(&a.rank));
    let best = peaks.first().map_or(0.0, |estimate| estimate.rank);
    let mut candidates: Vec<PeriodEstimate> = Vec::new();
    for estimate in peaks {
        if estimate.rank < best * 0.42 || candidates.len() == 3 {
            break;
        }
        if candidates
            .iter()
            .all(|other| (estimate.period / other.period - 1.0).abs() > 0.055)
        {
            candidates.push(estimate);
        }
    }
    Ok(candidates)
}

fn fit_pulse_period(onsets: &[Onset], period: f64, phase: f64, hop: f64) -> f64 {
    let tolerance = (period * 0.11).clamp(0.018, 0.045);
    let mut weights = 0.0;
    let (mut beats, mut beats_squared, mut errors, mut beat_errors) = (0.0, 0.0, 0.0, 0.0);
    let mut extent: Option<(f64, f64)> = None;
    for onset in onsets {
        let beat = ((onset.seconds - phase) / period).round();
        let error = onset.seconds - (phase + beat * period);
        if error.abs() <= tolerance {
            let weight = onset.strength.sqrt() * (-0.5 * (error / tolerance).powi(2)).exp();
            weights += weight;
            beats += weight * beat;
            beats_squared += weight * beat * beat;
            errors += weight * error;
            beat_errors += weight * beat * error;
            extent = Some((extent.map_or(beat, |(first, _)| first), beat));
        }
    }
    let variance = weights * beats_squared - beats * beats;
    if extent.is_some_and(|(first, last)| last - first >= 3.0) && variance > f64::EPSILON {
        let adjustment = (weights * beat_errors - beats * errors) / variance;
        period + adjustment.clamp(-hop, hop)
    } else {
        period
    }
}

fn pulse_support(onsets: &[Onset], period: f64, hop: f64) -> (f64, f64, f64) {
    let (phase, support) = pulse_phase(onsets, period, hop);
    let tolerance = (period * 0.12).clamp(0.018, 0.048);
    let mut occupied = 0;
    let (mut first, mut previous) = (0.0, f64::NEG_INFINITY);
    for onset in onsets {
        let beat = ((onset.seconds - phase) / period).round();
        if beat > previous && (onset.seconds - phase - beat * period).abs() <= tolerance {
            if occupied == 0 {
                first = beat;
            }
            previous = beat;
            occupied += 1;
        }
    }
    // A plausible pulse should recur throughout the active span, including when
    // the envelope also correlates at subdivisions.
    let occupancy = f64::from(occupied) / (previous - first + 1.0).max(1.0);
    (phase, support, occupancy)
}

fn pulse_phase(onsets: &[Onset], period: f64, hop: f64) -> (f64, f64) {
    let tolerance = (period * 0.12).clamp(0.018, 0.048);
    let bins = (period / hop).round().max(4.0) as usize;
    let step = period / bins as f64;
    let mut histogram = vec![0.0; bins];
    for onset in onsets {
        let bin = (onset.seconds.rem_euclid(period) / step).round() as usize % bins;
        histogram[bin] += onset.strength;
    }
    let radius = ((3.0 * tolerance / step).ceil() as usize).min((bins - 1) / 2);
    let kernel: Vec<_> = (0..=radius)
        .map(|k| (-0.5 * (k as f64 * step / tolerance).powi(2)).exp())
        .collect();
    (0..bins)
        .map(|center| {
            let score = histogram[center]
                + (1..=radius)
                    .map(|offset| {
                        (histogram[(center + offset) % bins]
                            + histogram[(center + bins - offset) % bins])
                            * kernel[offset]
                    })
                    .sum::<f64>();
            (center as f64 * step, score)
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap_or_default()
}

fn suggest_downbeat(
    onsets: &[Onset],
    estimate: PeriodEstimate,
    meter: u8,
    duration: f64,
    hop: f64,
) -> f64 {
    let period = estimate.period;
    let phase = if period - estimate.phase < hop {
        0.0
    } else {
        estimate.phase
    };
    let meter = usize::from(meter.max(1));
    let tolerance = (period * 0.12).clamp(0.018, 0.048);
    let mut accents = vec![0.0; meter];
    for onset in onsets {
        let beat = ((onset.seconds - phase) / period).round();
        let error = (onset.seconds - phase - beat * period).abs();
        if beat >= 0.0 && error <= tolerance * 1.8 {
            let index = beat as usize % meter;
            accents[index] += onset.strength * (-0.5 * (error / tolerance).powi(2)).exp();
        }
    }
    // A missing first beat often means a pickup. Favor a later beat only
    // when its recurring accents are appreciably stronger.
    let mean = accents.iter().sum::<f64>() / meter as f64;
    let beat = accents
        .iter()
        .enumerate()
        .filter(|(i, _)| phase + *i as f64 * period < duration)
        .max_by(|(a, av), (b, bv)| {
            let score = |i: usize, value: f64| value - 0.25 * mean * i as f64;
            score(*a, **av).total_cmp(&score(*b, **bv))
        })
        .map_or(0, |(index, _)| index);
    let result = phase + beat as f64 * period;
    if result < 0.018 {
        0.0
    } else {
        result.min((duration - hop).max(0.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Clip, TrackKind};
    use crate::tempo::{TempoCurve, TempoPoint};
    use std::f64::consts::TAU;

    #[test]
    fn finds_the_fundamental_pulse_at_both_tempo_limits() {
        let rate = 16_000;
        let meter = [4, 4];
        let start = 0.193;
        for (bpm, seconds) in [(43.0, 16), (265.0, 9)] {
            let mut wave = WaveData {
                samples: vec![[0.0; 2]; rate as usize * seconds],
                sample_rate: rate,
            };
            let period = beat_seconds(bpm, meter);
            let beats = ((seconds as f64 - start - 0.19) / period) as usize;
            for beat in 0..beats {
                let start_frame = ((start + beat as f64 * period) * f64::from(rate)).round() as usize;
                let gain = if beat % 4 == 0 { 0.38 } else { 0.25 };
                for (i, frame) in wave.samples[start_frame..].iter_mut().take(1300).enumerate() {
                    let t = i as f64 / f64::from(rate);
                    let phase = TAU * 720.0 * t;
                    let hit = gain * (-65.0 * t).exp()
                        * (phase.sin() + 0.55 * (3.6 * phase).sin() + 0.3 * (7.4 * phase).sin());
                    *frame = [hit as f32, (hit * 0.78) as f32];
                }
            }
            let analysis = analyze_wave(&wave, meter, &AtomicBool::new(false)).unwrap();
            let best = analysis.candidates.first().expect("repeating pulse");
            assert!((best.bpm - bpm).abs() <= 0.1, "{bpm}: {:?}", analysis.candidates);
            assert!((best.downbeat_seconds - start).abs() < 0.02, "{best:?}");
        }
    }

    #[test]
    fn identifies_pulse_under_pickups_and_opposite_polarity_guitar() {
        let rate = 16_000;
        let bpm = 176.0;
        let meter = [4, 4];
        let downbeat = 0.319;
        let mut wave = WaveData {
            samples: vec![[0.0; 2]; rate as usize * 6],
            sample_rate: rate,
        };
        let mut strum = |seconds: f64, strength: f64| {
            let start = (seconds * f64::from(rate)).round() as usize;
            for (i, frame) in wave.samples[start..].iter_mut().take(1_400).enumerate() {
                let elapsed = i as f64 / f64::from(rate);
                let signal = ((TAU * 165.0 * elapsed).sin() + 0.6 * (TAU * 780.0 * elapsed).sin())
                    * (-52.0 * elapsed).exp()
                    * strength;
                frame[0] += signal as f32;
                frame[1] -= signal as f32;
            }
        };
        let period = beat_seconds(bpm, meter);
        strum(downbeat - period / 2.0, 0.10);
        for beat in 0..16 {
            let push_pull = if beat % 2 == 0 { 0.0 } else { 0.010 };
            strum(
                downbeat + beat as f64 * period + push_pull,
                if beat % 4 == 0 { 0.65 } else { 0.23 },
            );
        }
        let analysis = analyze_wave(&wave, meter, &AtomicBool::new(false)).unwrap();
        let best = analysis
            .candidates
            .first()
            .expect("a repeating riff provides a pulse");
        assert!((best.bpm - bpm).abs() < 1.0, "{:?}", analysis.candidates);
        assert!((best.downbeat_seconds - downbeat).abs() < 0.025, "{best:?}");
        assert!(!analysis.weak_pulse);
    }

    #[test]
    fn silence_has_no_detected_tempo_and_cancelled_analysis_returns_no_result() {
        let wave = WaveData {
            samples: vec![[0.0; 2]; 32_000],
            sample_rate: 16_000,
        };
        let analysis = analyze_wave(&wave, [4, 4], &AtomicBool::new(false)).unwrap();
        assert!(analysis.candidates.is_empty() && analysis.weak_pulse);
        assert!(analyze_wave(&wave, [4, 4], &AtomicBool::new(true)).is_err());
    }

    #[test]
    fn keeps_clip_seconds_trim_and_pickup_in_constant_and_automated_tempo() {
        let mut project = Project::new();
        let track = project.add_track(TrackKind::Audio);
        let clip = Uuid::new_v4();
        project.find_track_mut(track).unwrap().clips.push(Clip {
            id: clip,
            name: "Trimmed guitar".into(),
            start_beat: 3.0,
            length_beats: 11.0,
            source_offset_beats: 1.0,
            locked: false,
            source_clip: None,
            audio_edit: AudioClipEdit {
                gain_db: -4.0,
                ..Default::default()
            },
            warp_source: None,
            midi_controls: Vec::new(),
            content: ClipContent::Audio {
                path: "guitar.wav".into(),
                peaks: vec![0.4],
                source_duration_seconds: 20.0,
            },
        });
        project
            .set_tempo_map(vec![
                TempoPoint::new(2.0, 147.0, TempoCurve::Linear),
                TempoPoint::new(7.0, 103.0, TempoCurve::Step),
            ])
            .unwrap();
        let source = TempoSource::from_clip(&project, clip).unwrap();
        let original = project.find_clip(clip).unwrap();
        let span = project.clip_audio_span(original);
        let mut grid = TempoGrid {
            bpm: 156.0,
            downbeat_seconds: 0.625,
            bar: Some(1),
            set_project_tempo: true,
        };
        assert!(source.apply(&project, grid).is_err());
        grid.bar = Some(3);
        for set_tempo in [true, false] {
            grid.set_project_tempo = set_tempo;
            let result = source.apply(&project, grid).unwrap();
            let moved = result.find_clip(clip).unwrap();
            let delta = result.seconds_between(moved.start_beat, 2.0 * project.beats_per_bar());
            assert!((delta - grid.downbeat_seconds).abs() < 1e-8);
            for (actual, expected) in result.clip_audio_span(moved).into_iter().zip(span) {
                assert!((actual - expected).abs() < 1e-8, "{actual} != {expected}");
            }
            assert_eq!(moved.audio_edit, original.audio_edit);
            if set_tempo {
                assert_eq!(result.bpm, grid.bpm);
                assert!(result.tempo_map.is_empty());
            } else {
                assert_eq!(result.tempo_map, project.tempo_map);
                assert_eq!(result.bpm, project.bpm);
            }
        }
        assert_eq!(project.find_clip(clip).unwrap().start_beat, 3.0);
        project.find_clip_mut(clip).unwrap().source_offset_beats += 0.5;
        assert!(!source.matches(&project));
    }

    #[test]
    fn click_uses_absolute_sample_positions_and_accented_downbeats() {
        let rate = 44_100;
        let period = beat_seconds(137.0, [4, 4]);
        let downbeat = 0.216_7;
        let mut output = vec![[0.0; 2]; rate as usize * 5];
        mix_click(&mut output, rate, downbeat, period, 4, 0.17);
        let click_peak = |beat: i32| {
            let start = ((downbeat + f64::from(beat) * period) * f64::from(rate)).round() as usize;
            assert_eq!(output[start - 1], [0.0; 2]);
            output[start..start + 1000]
                .iter()
                .map(|frame| frame[0].abs())
                .fold(0.0, f32::max)
        };
        assert!(click_peak(0) > click_peak(1) * 1.35);
        assert!(click_peak(8) > 0.1);
    }
}
