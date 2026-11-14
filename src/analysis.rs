//! Offline monophonic transcription of recorded audio, without generated notes.
//!
//! Pitch estimation implements a squared difference function, cumulative-mean
//! normalization, first-minimum thresholding and parabolic lag refinement from
//! de Cheveigne & Kawahara's YIN method (JASA 2002, doi:10.1121/1.1458024).
//! This is an original, deliberately limited implementation, not a complete
//! polyphonic transcription or the unavailable Noctave composition engine.
use crate::ideas::{IdeaRole, PhraseRange, PitchObservation};
use crate::model::{Note, WaveData};
use std::sync::atomic::{AtomicBool, Ordering};

const ANALYSIS_RATE: u32 = 8_000;
const HOP: usize = 80;
const WINDOW: usize = 768;
const MIN_NOTE_SECONDS: f64 = 0.055;

#[derive(Clone, Debug)]
pub struct AnalysisResult {
    pub notes: Vec<Note>,
    pub observations: Vec<PitchObservation>,
    pub phrases: Vec<PhraseRange>,
    /// Mean periodicity confidence of accepted frames, not a calibrated
    /// probability that a musical interpretation is correct.
    pub confidence: f32,
    pub warnings: Vec<String>,
}

#[derive(Clone, Copy)]
struct Frame {
    rms: f32,
    pitch: Option<u8>,
    confidence: f32,
    frequency_hz: f64,
}
struct Segment {
    pitch: u8,
    start: usize,
    last: usize,
    voiced: usize,
    confidence: f32,
    rms: f32,
    log_frequency: f64,
}

pub fn analyze_wave(wave: &WaveData, bpm: f64, role: &str) -> Result<AnalysisResult, String> {
    analyze_wave_with_cancel(wave, bpm, role, &AtomicBool::new(false))
}

/// Analyze offline audio while allowing its worker to stop between small chunks.
/// Cancelling never publishes partial notes or modifies the source recording.
pub fn analyze_wave_with_cancel(
    wave: &WaveData,
    bpm: f64,
    role: &str,
    cancelled: &AtomicBool,
) -> Result<AnalysisResult, String> {
    analyze_wave_checked(wave, bpm, role, &|| cancelled.load(Ordering::Relaxed))
}

/// Source evidence retains the actual detected register. Bass register mapping
/// belongs to interpretation, so role/strength edits never destroy observations.
pub fn analyze_reference_with_cancel(
    wave: &WaveData,
    bpm: f64,
    role: &str,
    cancelled: &AtomicBool,
) -> Result<AnalysisResult, String> {
    analyze_checked(wave, bpm, role, false, &|| {
        cancelled.load(Ordering::Relaxed)
    })
}

fn check_cancelled(cancelled: &impl Fn() -> bool) -> Result<(), String> {
    if cancelled() {
        Err("Pitch analysis cancelled".into())
    } else {
        Ok(())
    }
}

fn analyze_wave_checked(
    wave: &WaveData,
    bpm: f64,
    role: &str,
    cancelled: &impl Fn() -> bool,
) -> Result<AnalysisResult, String> {
    analyze_checked(wave, bpm, role, true, cancelled)
}

fn analyze_checked(
    wave: &WaveData,
    bpm: f64,
    role: &str,
    legacy_bass_mapping: bool,
    cancelled: &impl Fn() -> bool,
) -> Result<AnalysisResult, String> {
    check_cancelled(cancelled)?;
    if !bpm.is_finite() || !(20.0..=400.0).contains(&bpm) {
        return Err("Analysis tempo must be between 20 and 400 BPM".into());
    }
    if !(4_000..=384_000).contains(&wave.sample_rate) {
        return Err("Analysis needs an audio sample rate between 4 and 384 kHz".into());
    }
    if wave.samples.is_empty() {
        return Err("There is no recorded audio to analyze".into());
    }
    for samples in wave.samples.chunks(4096) {
        check_cancelled(cancelled)?;
        if samples.iter().flatten().any(|s| !s.is_finite()) {
            return Err("Recorded audio contains non-finite samples".into());
        }
    }
    if wave.duration_seconds() > 600.0 {
        return Err("Analyze a take of up to 10 minutes; split longer recordings first".into());
    }
    let role = IdeaRole::classify(role);
    if !role.supports_pitch() {
        return Err("This analyzer estimates one pitched voice. Beatbox/drum classification needs a calibrated percussion model and is not implemented".into());
    }
    let bass = role == IdeaRole::Bass;
    let mut warnings = vec!["Monophonic pitch transcript: review note boundaries and octave choices before applying. Chords and multiple simultaneous voices are not resolved.".into()];
    if bass && legacy_bass_mapping {
        warnings.push("Bass role folds detected pitches by octaves into MIDI notes 28–55; the raw recording remains unchanged.".into());
    }

    // Compare AC energy, not capture DC. A shared interface offset can otherwise
    // hide stereo cancellation and turn an audible opposite-polarity take into
    // silence after the mono mean is removed. Welford accumulation keeps this
    // decision stable when the useful signal is much quieter than the offset.
    let mut means = [0.0_f64; 3];
    let mut powers = [0.0_f64; 3];
    let mut count = 0.0_f64;
    for samples in wave.samples.chunks(4096) {
        check_cancelled(cancelled)?;
        for f in samples {
            let mid = (f[0] as f64 + f[1] as f64) * 0.5;
            count += 1.0;
            for (index, value) in [f[0] as f64, f[1] as f64, mid].into_iter().enumerate() {
                let delta = value - means[index];
                means[index] += delta / count;
                powers[index] += delta * (value - means[index]);
            }
        }
    }
    let channel = if powers[2] < powers[0].max(powers[1]) * 0.1 {
        warnings.push("Stereo channels partly cancel; analysis uses the louder channel.".into());
        Some(usize::from(powers[1] > powers[0]))
    } else {
        None
    };
    let (mut signal, rate) = resample_mono(wave, channel, cancelled)?;
    let mut sum = 0.0_f64;
    for samples in signal.chunks(4096) {
        check_cancelled(cancelled)?;
        sum += samples.iter().map(|s| *s as f64).sum::<f64>();
    }
    let mean = sum / signal.len().max(1) as f64;
    let mut peak = 0.0_f32;
    for samples in signal.chunks_mut(4096) {
        check_cancelled(cancelled)?;
        for sample in samples {
            *sample -= mean as f32;
            peak = peak.max(sample.abs());
        }
    }
    check_cancelled(cancelled)?;
    if peak < 1e-6 {
        return Ok(AnalysisResult {
            notes: Vec::new(),
            observations: Vec::new(),
            phrases: Vec::new(),
            confidence: 0.0,
            warnings: vec!["No audible pitched signal was detected.".into()],
        });
    }
    for samples in signal.chunks_mut(4096) {
        check_cancelled(cancelled)?;
        for sample in samples {
            *sample /= peak;
        }
    }
    // Precompute the normalized 8 kHz signal once. The original WaveData is
    // never resampled, normalized, trimmed or otherwise modified.
    let hop = ((HOP as u64 * rate as u64) / ANALYSIS_RATE as u64).max(1) as usize;
    let window = ((WINDOW as u64 * rate as u64) / ANALYSIS_RATE as u64).max(256) as usize;
    let frames_count = signal.len().div_ceil(hop);
    let mut frames = Vec::with_capacity(frames_count);
    let mut buffer = vec![0.0_f32; window];
    // Vocal humming excludes sub-60 Hz rumble such as persistent mains-family
    // components. Low instruments retain their existing register; this does
    // not transpose the input or change the captured waveform.
    let minimum_hz = match role {
        IdeaRole::Bass => 30.0,
        IdeaRole::VocalMelody => 60.0,
        _ => 50.0,
    };
    let maximum_hz = 1_600.0;
    for index in 0..frames_count {
        check_cancelled(cancelled)?;
        let center = (index * hop + hop / 2).min(signal.len() - 1);
        let envelope_start = center.saturating_sub(hop);
        let envelope_end = (center + hop).min(signal.len());
        let rms = (signal[envelope_start..envelope_end]
            .iter()
            .map(|s| s * s)
            .sum::<f32>()
            / (envelope_end - envelope_start).max(1) as f32)
            .sqrt();
        let gate = 0.035;
        let estimate = if rms >= gate {
            for (offset, sample) in buffer.iter_mut().enumerate() {
                let source_index = center as isize + offset as isize - window as isize / 2;
                *sample = if source_index >= 0 {
                    signal.get(source_index as usize).copied().unwrap_or(0.0)
                } else {
                    0.0
                };
            }
            estimate_pitch(&buffer, rate, minimum_hz, maximum_hz)
        } else {
            None
        };
        let (pitch, confidence, frequency_hz) = match estimate {
            Some((frequency, confidence)) => {
                let midi = (69.0 + 12.0 * (frequency / 440.0).log2()).round();
                if (0.0..=127.0).contains(&midi) {
                    (Some(midi as u8), confidence, frequency)
                } else {
                    (None, 0.0, 0.0)
                }
            }
            None => (None, 0.0, 0.0),
        };
        frames.push(Frame {
            rms,
            pitch,
            confidence,
            frequency_hz,
        });
    }
    let seconds_per_frame = hop as f64 / rate as f64;
    if role == IdeaRole::VocalMelody {
        stabilize_vocal_pitches(&mut frames, seconds_per_frame, cancelled)?;
    } else {
        // Instruments retain short exact semitone changes. Voices instead use
        // continuous pitch below, so rounding near a key boundary cannot turn
        // one slightly detuned sustain into a sequence of adjacent MIDI notes.
        let original = frames.clone();
        for index in 1..frames.len().saturating_sub(1) {
            if index % 1024 == 0 {
                check_cancelled(cancelled)?;
            }
            if let (Some(a), Some(b), Some(c)) = (
                original[index - 1].pitch,
                original[index].pitch,
                original[index + 1].pitch,
            ) {
                let mut pitches = [a, b, c];
                pitches.sort();
                frames[index].pitch = Some(pitches[1]);
            }
        }
    }

    let mut segments = Vec::new();
    let mut current: Option<Segment> = None;
    for (index, frame) in frames.iter().enumerate() {
        if index % 1024 == 0 {
            check_cancelled(cancelled)?;
        }
        let Some(pitch) = frame.pitch else {
            continue;
        };
        let new_onset = is_note_onset(&frames, index, role == IdeaRole::VocalMelody);
        let continues = current.as_ref().is_some_and(|segment| {
            segment.pitch == pitch
                && index - segment.last <= 3
                && !(new_onset && index - segment.start > 6)
        });
        if continues {
            let segment = current.as_mut().unwrap();
            segment.last = index;
            segment.voiced += 1;
            segment.confidence += frame.confidence;
            segment.rms += frame.rms;
            segment.log_frequency += frame.frequency_hz.ln() * frame.confidence as f64;
        } else {
            if let Some(segment) = current.take() {
                segments.push(segment);
            }
            current = Some(Segment {
                pitch,
                start: index,
                last: index,
                voiced: 1,
                confidence: frame.confidence,
                rms: frame.rms,
                log_frequency: frame.frequency_hz.ln() * frame.confidence as f64,
            });
        }
    }
    if let Some(segment) = current {
        segments.push(segment);
    }
    let mut notes = Vec::new();
    let mut observations = Vec::new();
    let mut total_confidence = 0.0;
    let mut total_voiced = 0;
    for segment in segments {
        check_cancelled(cancelled)?;
        if segment.voiced < 4 {
            continue;
        }
        let mut start = segment.start;
        let mut end = segment.last + 1;
        // Align onset/offset toward the short RMS envelope when the longer
        // pitch window temporarily rejects a boundary frame.
        while start > 0
            && segment.start - start < 3
            && frames[start - 1].pitch.is_none()
            && frames[start - 1].rms >= 0.035
        {
            start -= 1;
        }
        while end < frames.len()
            && end - segment.last <= 3
            && frames[end].pitch.is_none()
            && frames[end].rms >= 0.035
        {
            end += 1;
        }
        let start_seconds = start as f64 * seconds_per_frame;
        let end_seconds = (end as f64 * seconds_per_frame).min(wave.duration_seconds());
        if end_seconds - start_seconds < MIN_NOTE_SECONDS {
            continue;
        }
        let mut pitch = segment.pitch;
        if bass && legacy_bass_mapping {
            while pitch > 55 {
                pitch -= 12;
            }
            while pitch < 28 {
                pitch += 12;
            }
        }
        let rms = segment.rms / segment.voiced as f32;
        notes.push(Note {
            string_position: None,
            pitch,
            start_beat: start_seconds * bpm / 60.0,
            length_beats: (end_seconds - start_seconds) * bpm / 60.0,
            velocity: (rms * 1.15).clamp(0.15, 1.0),
        });
        observations.push(PitchObservation {
            frequency_hz: (segment.log_frequency / segment.confidence.max(1e-12) as f64).exp()
                as f32,
            confidence: (segment.confidence / segment.voiced as f32).clamp(0.0, 1.0),
        });
        total_confidence += segment.confidence;
        total_voiced += segment.voiced;
    }
    // Estimated boundaries may approach each other; the output is explicitly
    // monophonic, so a following onset ends the previous note.
    for index in 0..notes.len().saturating_sub(1) {
        notes[index].length_beats = notes[index]
            .length_beats
            .min(notes[index + 1].start_beat - notes[index].start_beat);
    }
    let mut index = 0;
    while index < notes.len() {
        if notes[index].length_beats <= 0.0 {
            notes.remove(index);
            observations.remove(index);
        } else {
            index += 1;
        }
    }
    let mut phrases: Vec<PhraseRange> = Vec::new();
    // A sustained rest of 300 ms separates performed phrases. Shorter rests
    // remain inside their phrase; both raw notes and phrase times stay relative
    // to this clip at the supplied tempo until the caller maps its tempo lane.
    let phrase_gap_beats = 0.3 * bpm / 60.0;
    for note in &notes {
        if let Some(phrase) = phrases.last_mut()
            && note.start_beat - phrase.end_beat < phrase_gap_beats
        {
            phrase.end_beat = note.start_beat + note.length_beats;
        } else {
            phrases.push(PhraseRange {
                start_beat: note.start_beat,
                end_beat: note.start_beat + note.length_beats,
            });
        }
    }
    let confidence = if total_voiced > 0 {
        (total_confidence / total_voiced as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };
    if notes.is_empty() {
        warnings.push("No sufficiently stable pitched notes were detected. Noise, percussion or overlapping voices can produce this result.".into());
    } else if confidence < 0.85 {
        warnings.push(
            "Periodicity is weak in parts of this take; review the transcript carefully.".into(),
        );
    }
    check_cancelled(cancelled)?;
    Ok(AnalysisResult {
        notes,
        observations,
        phrases,
        confidence,
        warnings,
    })
}

fn is_note_onset(frames: &[Frame], index: usize, vocal: bool) -> bool {
    if index == 0 {
        return false;
    }
    let previous = frames[index - 1];
    let current = frames[index];
    if vocal {
        // Hum loudness can pulse independently of note attacks. A vocal
        // re-attack needs an actual breath/gated frame, not a single relative
        // amplitude jump inside a continuously voiced note.
        previous.pitch.is_none() && previous.rms < 0.035 && current.rms >= 0.035
    } else {
        current.rms > previous.rms * 2.0 && previous.rms < 0.18
    }
}

fn median(values: &mut [f64]) -> f64 {
    values.sort_by(f64::total_cmp);
    let middle = values.len() / 2;
    if values.len().is_multiple_of(2) {
        (values[middle - 1] + values[middle]) * 0.5
    } else {
        values[middle]
    }
}

/// Interpret a continuously voiced contour before quantizing its pitch. The
/// 130 ms median removes transient estimates; a confirmed 80–100 ms change
/// beyond 70 cents starts a note, while a 400 ms anchor follows slow tuning
/// drift. The last 60 ms must form a plateau within 20 cents.
/// These spans are independent of tempo and do not snap source note timing.
/// Rests and clear vocal re-attacks start independent contours.
fn stabilize_vocal_pitches(
    frames: &mut [Frame],
    seconds_per_frame: f64,
    cancelled: &impl Fn() -> bool,
) -> Result<(), String> {
    let mut contour = Vec::new();
    let mut previous = None;
    for index in 0..frames.len() {
        if index % 1024 == 0 {
            check_cancelled(cancelled)?;
        }
        if frames[index].pitch.is_none() {
            continue;
        }
        if previous.is_some_and(|last| index - last > 3) || is_note_onset(frames, index, true) {
            stabilize_vocal_contour(frames, &contour, seconds_per_frame, cancelled)?;
            contour.clear();
        }
        contour.push(index);
        previous = Some(index);
    }
    stabilize_vocal_contour(frames, &contour, seconds_per_frame, cancelled)
}

fn stabilize_vocal_contour(
    frames: &mut [Frame],
    contour: &[usize],
    seconds_per_frame: f64,
    cancelled: &impl Fn() -> bool,
) -> Result<(), String> {
    if contour.is_empty() {
        return Ok(());
    }
    let mut midi = Vec::with_capacity(contour.len());
    for (position, index) in contour.iter().enumerate() {
        if position % 1024 == 0 {
            check_cancelled(cancelled)?;
        }
        midi.push(69.0 + 12.0 * (frames[*index].frequency_hz / 440.0).log2());
    }
    let smooth_radius = (0.06 / seconds_per_frame).round().max(1.0) as usize;
    let anchor_count = (0.4 / seconds_per_frame).round().max(3.0) as usize;
    let confirmation_count = (0.08 / seconds_per_frame).ceil().max(4.0) as usize;
    let plateau_count = (0.06 / seconds_per_frame).ceil().max(4.0) as usize;
    let mut smooth = Vec::with_capacity(contour.len());
    for index in 0..contour.len() {
        if index % 1024 == 0 {
            check_cancelled(cancelled)?;
        }
        let start = index.saturating_sub(smooth_radius);
        let end = (index + smooth_radius + 1).min(midi.len());
        smooth.push(median(&mut midi[start..end].to_vec()));
    }
    // The first partial pitch window can land on a vibrato crest or a scoop.
    // Stable first notes use an 80 ms seed, preserving brief chromatic attacks.
    // An unsettled start needs the longer local anchor to cover a vibrato cycle.
    let initial = &midi[..midi.len().min(confirmation_count)];
    let initial_low = initial.iter().copied().fold(f64::INFINITY, f64::min);
    let initial_high = initial.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let seed_count = if initial_high - initial_low <= 0.12 {
        confirmation_count
    } else {
        anchor_count
    };
    let seed = median(&mut smooth[..smooth.len().min(seed_count)].to_vec());
    let mut history = vec![seed; smooth.len().min(seed_count)];
    let mut segment_start = 0;
    let mut candidate: Option<(usize, f64, f64)> = None;
    let mut boundaries = Vec::new();
    for index in 1..smooth.len() {
        if index % 1024 == 0 {
            check_cancelled(cancelled)?;
        }
        let anchor =
            candidate.map_or_else(|| median(&mut history.clone()), |(_, anchor, _)| anchor);
        let difference = smooth[index] - anchor;
        if candidate.is_none() && difference.abs() >= 0.7 {
            candidate = Some((index, anchor, difference.signum()));
        }
        if let Some((start, anchor, direction)) = candidate {
            if (smooth[index] - anchor) * direction < 0.55 {
                // An unconfirmed excursion belongs to the current sustain.
                // Retain its acoustic samples, without publishing a new note.
                for value in &smooth[start..=index] {
                    history.push(*value);
                }
                candidate = None;
            } else if index + 1 - start >= confirmation_count {
                let plateau_start = (index + 1 - plateau_count).max(start);
                let plateau = &smooth[plateau_start..=index];
                let low = plateau.iter().copied().fold(f64::INFINITY, f64::min);
                let high = plateau.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                let target = median(&mut plateau.to_vec());
                // A full semitone step can establish a short deliberate note.
                // Marginal changes need longer support, since vibrato often
                // spends a few frames on either side of this outer band.
                let shift = (target - anchor) * direction;
                let required_count = if shift >= 0.85 {
                    confirmation_count
                } else {
                    (0.1 / seconds_per_frame).ceil() as usize
                };
                if high - low <= 0.2 && shift >= 0.7 && index + 1 - start >= required_count {
                    boundaries.push((segment_start, start));
                    segment_start = start;
                    history = smooth[start..=index].to_vec();
                    candidate = None;
                }
            }
        } else {
            history.push(smooth[index]);
        }
        if history.len() > anchor_count {
            history.drain(..history.len() - anchor_count);
        }
    }
    boundaries.push((segment_start, contour.len()));
    for (start, end) in boundaries {
        check_cancelled(cancelled)?;
        let pitch = median(&mut midi[start..end].to_vec())
            .round()
            .clamp(0.0, 127.0) as u8;
        for index in &contour[start..end] {
            frames[*index].pitch = Some(pitch);
        }
    }
    Ok(())
}

fn estimate_pitch(frame: &[f32], rate: u32, min_hz: f64, max_hz: f64) -> Option<(f64, f32)> {
    let minimum_lag = ((rate as f64 / max_hz).floor() as usize).max(2);
    let maximum_lag = ((rate as f64 / min_hz).ceil() as usize).min(frame.len() / 2 - 1);
    if minimum_lag >= maximum_lag {
        return None;
    }
    let span = frame.len() - maximum_lag;
    let mut difference = vec![0.0_f64; maximum_lag + 1];
    for lag in 1..=maximum_lag {
        difference[lag] = frame[..span]
            .iter()
            .zip(&frame[lag..lag + span])
            .map(|(a, b)| (*a as f64 - *b as f64).powi(2))
            .sum();
    }
    let mut normalized = vec![1.0_f64; maximum_lag + 1];
    let mut cumulative = 0.0;
    for lag in 1..=maximum_lag {
        cumulative += difference[lag];
        normalized[lag] = if cumulative > 1e-15 {
            difference[lag] * lag as f64 / cumulative
        } else {
            1.0
        };
    }
    let mut lag = minimum_lag;
    let mut selected = None;
    while lag < maximum_lag {
        if normalized[lag] < 0.18 {
            while lag < maximum_lag && normalized[lag + 1] < normalized[lag] {
                lag += 1;
            }
            selected = Some(lag);
            break;
        }
        lag += 1;
    }
    let lag = selected?;
    let confidence = (1.0 - normalized[lag]).clamp(0.0, 1.0) as f32;
    let refined = if lag > 0 && lag < maximum_lag {
        let denominator = normalized[lag - 1] - 2.0 * normalized[lag] + normalized[lag + 1];
        lag as f64
            + if denominator.abs() > 1e-12 {
                (0.5 * (normalized[lag - 1] - normalized[lag + 1]) / denominator).clamp(-0.5, 0.5)
            } else {
                0.0
            }
    } else {
        lag as f64
    };
    let frequency = rate as f64 / refined;
    (frequency >= min_hz && frequency <= max_hz).then_some((frequency, confidence))
}

/// Windowed-sinc low-pass resampling avoids introducing aliased pitches when
/// bringing high-rate recordings down to the analysis rate. The kernel is
/// cached by fractional resampling phase; common 44.1/48/96 kHz rates reuse it.
fn resample_mono(
    wave: &WaveData,
    channel: Option<usize>,
    cancelled: &impl Fn() -> bool,
) -> Result<(Vec<f32>, u32), String> {
    let sample = |index: usize| match channel {
        Some(channel) => wave.samples[index][channel],
        None => ((wave.samples[index][0] as f64 + wave.samples[index][1] as f64) * 0.5) as f32,
    };
    if wave.sample_rate <= ANALYSIS_RATE {
        let mut output = Vec::with_capacity(wave.samples.len());
        for start in (0..wave.samples.len()).step_by(4096) {
            check_cancelled(cancelled)?;
            output.extend((start..(start + 4096).min(wave.samples.len())).map(sample));
        }
        return Ok((output, wave.sample_rate));
    }
    let ratio = wave.sample_rate as f64 / ANALYSIS_RATE as f64;
    let radius = (12.0 * ratio).ceil() as isize;
    let cutoff = 0.45 / ratio;
    let output_count = (wave.samples.len() as f64 / ratio).ceil() as usize;
    let mut output = Vec::with_capacity(output_count);
    let mut kernels = std::collections::HashMap::<u64, Vec<f64>>::new();
    for index in 0..output_count {
        if index % 256 == 0 {
            check_cancelled(cancelled)?;
        }
        let position = index as f64 * ratio;
        let center = position.floor() as isize;
        let fraction = position - center as f64;
        // 1e-6 phase quantization has sub-sample timing error far below a note.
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
        let mut sum = 0.0;
        let mut weights = 0.0;
        for (kernel_index, weight) in kernel.iter().enumerate() {
            let source = center + kernel_index as isize - radius;
            if source >= 0 && (source as usize) < wave.samples.len() {
                sum += sample(source as usize) as f64 * weight;
                weights += weight;
            }
        }
        output.push(if weights.abs() > 1e-12 {
            (sum / weights) as f32
        } else {
            0.0
        });
    }
    check_cancelled(cancelled)?;
    Ok((output, ANALYSIS_RATE))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    fn sine_sequence(parts: &[(f64, f64)]) -> WaveData {
        let rate = 48_000;
        let mut samples = Vec::new();
        for &(frequency, duration) in parts {
            for index in 0..(duration * rate as f64).round() as usize {
                let value = if frequency == 0.0 {
                    0.0
                } else {
                    (std::f64::consts::TAU * frequency * index as f64 / rate as f64).sin() as f32
                        * 0.4
                };
                samples.push([value, value]);
            }
        }
        WaveData {
            samples,
            sample_rate: rate,
        }
    }
    fn vocal_contour(
        duration: f64,
        pitch: impl Fn(f64) -> f64,
        gain: impl Fn(f64) -> f64,
    ) -> WaveData {
        let rate = 8_000;
        let mut phase = 0.0;
        WaveData {
            sample_rate: rate,
            samples: (0..((duration + 0.2) * f64::from(rate)).round() as usize)
                .map(|index| {
                    let time = index as f64 / f64::from(rate) - 0.1;
                    let value = if (0.0..duration).contains(&time) {
                        let frequency = 440.0 * 2.0_f64.powf((pitch(time) - 69.0) / 12.0);
                        phase += std::f64::consts::TAU * frequency / f64::from(rate);
                        ((phase.sin() + 0.2 * (phase * 2.0).sin()) * gain(time)) as f32
                    } else {
                        0.0
                    };
                    [value, value]
                })
                .collect(),
        }
    }
    fn analyze_vocal(wave: &WaveData) -> AnalysisResult {
        analyze_reference_with_cancel(
            wave,
            120.0,
            "Humming / vocal melody",
            &AtomicBool::new(false),
        )
        .unwrap()
    }
    #[test]
    fn one_detuned_vocal_sustain_crossing_a_rounding_boundary_stays_one_note() {
        let wave = vocal_contour(
            2.0,
            |time| 68.48 + 0.18 * (std::f64::consts::TAU * 5.0 * time).sin(),
            |_| 0.4,
        );
        let before = wave.samples.clone();
        let result = analyze_vocal(&wave);
        assert_eq!(result.notes.len(), 1, "{:?}", result.notes);
        assert!(result.notes[0].length_beats > 3.8);
        assert!((68..=69).contains(&result.notes[0].pitch));
        assert_eq!(result.observations.len(), 1);
        assert_eq!(wave.samples, before);
    }
    #[test]
    fn vocal_vibrato_and_brief_pitch_glitches_do_not_create_extra_notes() {
        for (label, wave) in [
            (
                "vibrato",
                vocal_contour(
                    2.0,
                    |time| 69.0 + 0.8 * (std::f64::consts::TAU * 5.0 * time).sin(),
                    |_| 0.4,
                ),
            ),
            (
                "40 ms excursion",
                vocal_contour(
                    1.6,
                    |time| {
                        if (0.65..0.69).contains(&time) {
                            71.0
                        } else {
                            69.0
                        }
                    },
                    |_| 0.4,
                ),
            ),
        ] {
            let result = analyze_vocal(&wave);
            assert_eq!(result.notes.len(), 1, "{label}: {:?}", result.notes);
            assert_eq!(result.notes[0].pitch, 69, "{label}");
            assert!(result.notes[0].length_beats > 2.9, "{label}");
        }
    }
    #[test]
    fn vocal_vibrato_is_stable_when_the_take_starts_on_a_crest_or_trough() {
        for phase in [0.0, 0.7, 1.4, 2.1, 2.8, 3.5, 4.2, 4.9, 5.6] {
            let wave = vocal_contour(
                1.83,
                |time| 69.0 + 0.8 * (std::f64::consts::TAU * 5.0 * time + phase).sin(),
                |_| 0.4,
            );
            let result = analyze_vocal(&wave);
            assert_eq!(result.notes.len(), 1, "phase={phase}: {:?}", result.notes);
            assert_eq!(result.notes[0].pitch, 69, "phase={phase}");
        }
    }
    #[test]
    fn slow_vocal_tuning_drift_is_one_sustain_without_losing_acoustic_evidence() {
        let wave = vocal_contour(2.4, |time| 68.2 + time / 2.4 * 0.85, |_| 0.4);
        let result = analyze_vocal(&wave);
        assert_eq!(result.notes.len(), 1, "{:?}", result.notes);
        assert!(result.notes[0].length_beats > 4.5);
        assert!((420.0..440.0).contains(&result.observations[0].frequency_hz));
    }
    #[test]
    fn vocal_loudness_pulses_without_a_breath_do_not_split_the_note() {
        let wave = vocal_contour(
            2.0,
            |_| 69.0,
            |time| {
                let pulse = (std::f64::consts::TAU * 5.0 * time).cos();
                0.4 * (0.1 + 0.9 * pulse * pulse)
            },
        );
        let result = analyze_vocal(&wave);
        assert_eq!(result.notes.len(), 1, "{:?}", result.notes);
        assert_eq!(result.notes[0].pitch, 69);
        assert!(result.notes[0].length_beats > 3.8);
    }
    #[test]
    fn deliberate_legato_semitones_and_short_vocal_notes_are_retained() {
        let wave = vocal_contour(
            1.09,
            |time| {
                if time < 0.3 {
                    69.0
                } else if time < 0.46 {
                    68.0
                } else if time < 0.68 {
                    69.0
                } else if time < 0.84 {
                    70.0
                } else {
                    72.0
                }
            },
            |_| 0.4,
        );
        let result = analyze_vocal(&wave);
        assert_eq!(
            result
                .notes
                .iter()
                .map(|note| note.pitch)
                .collect::<Vec<_>>(),
            vec![69, 68, 69, 70, 72],
            "{:?}",
            result.notes
        );
        assert!(result.notes[1].length_beats >= 0.18);
        assert!(result.notes[3].length_beats >= 0.18);
        assert_eq!(result.notes.len(), result.observations.len());
    }
    #[test]
    fn two_initial_short_legato_chromatic_notes_are_not_merged_by_the_seed() {
        for (first, second) in [(69, 68), (68, 69), (69, 70), (70, 69)] {
            for duration in [0.12, 0.16] {
                let wave = vocal_contour(
                    duration * 2.0,
                    |time| f64::from(if time < duration { first } else { second }),
                    |_| 0.4,
                );
                let result = analyze_vocal(&wave);
                assert_eq!(
                    result
                        .notes
                        .iter()
                        .map(|note| note.pitch)
                        .collect::<Vec<_>>(),
                    vec![first, second],
                    "{first} -> {second} ({duration}s): {:?}",
                    result.notes
                );
                assert!(result.notes.iter().all(|note| note.length_beats > 0.12));
            }
        }
    }
    #[test]
    fn vocal_breaths_and_same_pitch_re_attacks_are_retained() {
        let wave = sine_sequence(&[
            (440.0, 0.3),
            (0.0, 0.025),
            (440.0, 0.3),
            (0.0, 0.12),
            (440.0, 0.3),
        ]);
        let result = analyze_vocal(&wave);
        assert_eq!(
            result
                .notes
                .iter()
                .map(|note| note.pitch)
                .collect::<Vec<_>>(),
            vec![69, 69, 69],
            "{:?}",
            result.notes
        );
        assert!(
            result.notes[0].start_beat + result.notes[0].length_beats < result.notes[1].start_beat
        );
        assert!(
            result.notes[1].start_beat + result.notes[1].length_beats < result.notes[2].start_beat
        );
    }
    #[test]
    fn actual_two_pitches_and_rests_produce_expected_notes_and_timing() {
        let wave = sine_sequence(&[
            (0.0, 0.1),
            (440.0, 0.4),
            (0.0, 0.15),
            (523.251, 0.4),
            (0.0, 0.1),
        ]);
        let original = wave.samples.clone();
        let result = analyze_wave(&wave, 120.0, "melody").unwrap();
        assert_eq!(
            result.notes.iter().map(|n| n.pitch).collect::<Vec<_>>(),
            vec![69, 72]
        );
        assert!((result.notes[0].start_beat - 0.2).abs() < 0.12);
        assert!((result.notes[0].length_beats - 0.8).abs() < 0.15);
        assert!((result.notes[1].start_beat - 1.3).abs() < 0.12);
        assert!(result.confidence > 0.9);
        assert_eq!(wave.samples, original);
    }
    #[test]
    fn noise_and_silence_never_create_seeded_notes() {
        let mut state = 0x12345678_u32;
        let samples = (0..48_000)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                let sample = state as f32 / u32::MAX as f32 * 0.8 - 0.4;
                [sample, sample]
            })
            .collect();
        let noise = WaveData {
            samples,
            sample_rate: 48_000,
        };
        let result = analyze_wave(&noise, 120.0, "melody").unwrap();
        assert!(result.notes.is_empty());
        assert_eq!(result.confidence, 0.0);
        let silence = sine_sequence(&[(0.0, 0.5)]);
        assert!(
            analyze_wave(&silence, 120.0, "melody")
                .unwrap()
                .notes
                .is_empty()
        );
    }
    #[test]
    fn bass_role_preserves_pitch_class_in_lower_register() {
        let wave = sine_sequence(&[(0.0, 0.1), (440.0, 0.5), (0.0, 0.1)]);
        let result = analyze_wave(&wave, 90.0, "bass").unwrap();
        assert_eq!(result.notes.len(), 1);
        assert_eq!(result.notes[0].pitch, 45);
        assert!(result.warnings.iter().any(|w| w.contains("folds")));
    }

    #[test]
    fn reference_bass_keeps_actual_register_and_per_note_acoustic_observations() {
        let wave = sine_sequence(&[
            (0.0, 0.1),
            (441.9, 0.45),
            (0.0, 0.2),
            (523.251, 0.4),
            (0.0, 0.1),
        ]);
        let original = wave.samples.clone();
        let result =
            analyze_reference_with_cancel(&wave, 120.0, "Bass", &AtomicBool::new(false)).unwrap();
        assert_eq!(
            result
                .notes
                .iter()
                .map(|note| note.pitch)
                .collect::<Vec<_>>(),
            vec![69, 72]
        );
        assert_eq!(result.observations.len(), result.notes.len());
        assert!((result.observations[0].frequency_hz - 441.9).abs() < 2.0);
        assert!((result.observations[1].frequency_hz - 523.251).abs() < 2.0);
        assert!(
            result
                .observations
                .iter()
                .all(|observation| observation.confidence > 0.85 && observation.confidence <= 1.0)
        );
        assert_eq!(wave.samples, original);
        assert!(
            result
                .warnings
                .iter()
                .all(|warning| !warning.contains("folds"))
        );
    }

    #[test]
    fn sustained_rests_separate_phrases_without_changing_short_note_rests() {
        let wave = sine_sequence(&[
            (440.0, 0.3),
            (0.0, 0.1),
            (523.251, 0.3),
            (0.0, 0.6),
            (392.0, 0.35),
        ]);
        let result =
            analyze_reference_with_cancel(&wave, 120.0, "Melody", &AtomicBool::new(false)).unwrap();
        assert_eq!(result.notes.len(), 3);
        assert_eq!(result.phrases.len(), 2);
        assert_eq!(result.phrases[0].start_beat, result.notes[0].start_beat);
        assert_eq!(
            result.phrases[0].end_beat,
            result.notes[1].start_beat + result.notes[1].length_beats
        );
        assert_eq!(result.phrases[1].start_beat, result.notes[2].start_beat);
        assert!(
            result.notes[0].start_beat + result.notes[0].length_beats < result.notes[1].start_beat
        );
        assert!(result.phrases[1].start_beat - result.phrases[0].end_beat > 0.6);
    }

    #[test]
    fn pitched_rhythm_guitar_is_analyzed_and_drums_still_require_a_rhythm_model() {
        let wave = sine_sequence(&[(146.832, 0.4), (0.0, 0.1)]);
        let result =
            analyze_reference_with_cancel(&wave, 120.0, "Rhythm guitar", &AtomicBool::new(false))
                .unwrap();
        assert_eq!(result.notes.len(), 1);
        assert_eq!(result.notes[0].pitch, 50);
        assert!(
            analyze_reference_with_cancel(&wave, 120.0, "Generic rhythm", &AtomicBool::new(false))
                .is_err()
        );
        assert!(
            analyze_reference_with_cancel(&wave, 120.0, "Drums / beatbox", &AtomicBool::new(false))
                .is_err()
        );
    }

    #[test]
    fn reference_cancellation_never_publishes_notes_observations_or_phrases() {
        let wave = sine_sequence(&[(440.0, 0.4)]);
        assert_eq!(
            analyze_reference_with_cancel(&wave, 120.0, "Melody", &AtomicBool::new(true))
                .unwrap_err(),
            "Pitch analysis cancelled"
        );
        let silence = sine_sequence(&[(0.0, 0.3)]);
        let result =
            analyze_reference_with_cancel(&silence, 120.0, "Melody", &AtomicBool::new(false))
                .unwrap();
        assert!(
            result.notes.is_empty() && result.observations.is_empty() && result.phrases.is_empty()
        );
    }
    #[test]
    fn low_bass_and_out_of_phase_stereo_remain_detectable() {
        let mut wave = sine_sequence(&[(0.0, 0.1), (41.203, 0.6), (0.0, 0.1)]);
        for sample in &mut wave.samples {
            sample[1] = -sample[0];
        }
        let result = analyze_wave(&wave, 120.0, "bass").unwrap();
        assert_eq!(result.notes.len(), 1);
        assert_eq!(result.notes[0].pitch, 28);
        assert!(result.warnings.iter().any(|w| w.contains("cancel")));
    }
    #[test]
    fn vocal_role_rejects_mains_rumble_but_preserves_low_voice_and_instrument_roles() {
        let rumble = sine_sequence(&[(50.0, 0.5)]);
        let vocal = analyze_reference_with_cancel(
            &rumble,
            120.0,
            "Humming / vocal melody",
            &AtomicBool::new(false),
        )
        .unwrap();
        assert!(vocal.notes.is_empty(), "{:?}", vocal.notes);
        let bass =
            analyze_reference_with_cancel(&rumble, 120.0, "Bass", &AtomicBool::new(false)).unwrap();
        assert_eq!(bass.notes.len(), 1);
        assert_eq!(bass.notes[0].pitch, 31);
        let voice = sine_sequence(&[(116.54, 0.5), (0.0, 0.2), (392.0, 0.5)]);
        let before = voice.samples.clone();
        let vocal = analyze_reference_with_cancel(
            &voice,
            120.0,
            "Humming / vocal melody",
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(
            vocal.notes.iter().map(|n| n.pitch).collect::<Vec<_>>(),
            vec![46, 67]
        );
        assert!((vocal.observations[0].frequency_hz - 116.54).abs() < 1.0);
        assert_eq!(voice.samples, before);
    }
    #[test]
    fn quiet_humming_with_dc_and_stereo_polarity_keeps_register_and_source() {
        // A deterministic variation set, not a recorded voice corpus: one
        // monophonic harmonic tone with a little broadband capture noise.
        for rate in [8_000, 44_100, 96_000] {
            for gain in [0.25_f32, 0.002] {
                for inverse in [false, true] {
                    let mut state = 0x345678_u32;
                    let wave = WaveData {
                        sample_rate: rate,
                        samples: (0..(f64::from(rate) * 0.5) as usize)
                            .map(|index| {
                                let time = index as f64 / f64::from(rate);
                                let phase = std::f64::consts::TAU * 220.0 * time;
                                let tone = if (0.1..0.4).contains(&time) {
                                    (phase.sin() * 0.7
                                        + (phase * 2.0).sin() * 0.2
                                        + (phase * 3.0).sin() * 0.1)
                                        as f32
                                } else {
                                    0.0
                                };
                                state ^= state << 13;
                                state ^= state >> 17;
                                state ^= state << 5;
                                let noise = (state as f32 / u32::MAX as f32 - 0.5) * 0.01;
                                let value = (tone + noise) * gain;
                                [value + 0.2, if inverse { -value } else { value } + 0.2]
                            })
                            .collect(),
                    };
                    let original = wave.samples.clone();
                    let result = analyze_reference_with_cancel(
                        &wave,
                        120.0,
                        "Melody",
                        &AtomicBool::new(false),
                    )
                    .unwrap();
                    let case = format!("rate={rate}, gain={gain}, inverse={inverse}");
                    assert_eq!(result.notes.len(), 1, "{case}: {:?}", result.notes);
                    assert_eq!(result.notes[0].pitch, 57, "{case}");
                    assert!((result.notes[0].start_beat - 0.2).abs() < 0.08, "{case}");
                    assert!(
                        (result.observations[0].frequency_hz - 220.0).abs() < 1.0,
                        "{case}"
                    );
                    assert!(result.confidence > 0.9, "{case}");
                    assert_eq!(wave.samples, original);
                }
            }
        }
    }
    #[test]
    fn invalid_data_and_percussion_roles_return_explicit_errors() {
        let wave = sine_sequence(&[(440.0, 0.2)]);
        assert!(analyze_wave(&wave, f64::NAN, "melody").is_err());
        assert!(analyze_wave(&wave, 120.0, "beatbox drums").is_err());
        let mut invalid = wave;
        invalid.samples[0][0] = f32::INFINITY;
        assert!(analyze_wave(&invalid, 120.0, "bass").is_err());
    }
    #[test]
    fn cancellation_rejects_a_take_before_processing_without_modifying_source() {
        let wave = sine_sequence(&[(440.0, 0.2)]);
        let original = wave.samples.clone();
        let cancelled = AtomicBool::new(true);
        let result = analyze_wave_with_cancel(&wave, 120.0, "melody", &cancelled);
        assert_eq!(result.unwrap_err(), "Pitch analysis cancelled");
        assert_eq!(wave.samples, original);
    }
    #[test]
    fn cancellation_interrupts_sinc_resampling_after_work_has_started() {
        let wave = sine_sequence(&[(440.0, 2.0)]);
        let checks = Cell::new(0);
        let result = resample_mono(&wave, None, &|| {
            checks.set(checks.get() + 1);
            checks.get() >= 3
        });
        // Two 256-sample blocks were processed before cancellation was noticed.
        assert_eq!(checks.get(), 3);
        assert_eq!(result.unwrap_err(), "Pitch analysis cancelled");
    }
    #[test]
    fn cancellation_interrupts_pitch_frames_without_publishing_partial_notes() {
        // At the analysis rate, preprocessing finishes in a few chunks. This
        // token changes during the pitch-frame loop rather than at startup.
        let wave = WaveData {
            samples: (0..16_000)
                .map(|index| {
                    let sample =
                        (std::f64::consts::TAU * 440.0 * index as f64 / 8_000.0).sin() as f32 * 0.4;
                    [sample, sample]
                })
                .collect(),
            sample_rate: 8_000,
        };
        let original = wave.samples.clone();
        let checks = Cell::new(0);
        let result = analyze_wave_checked(&wave, 120.0, "melody", &|| {
            checks.set(checks.get() + 1);
            checks.get() >= 80
        });
        assert_eq!(checks.get(), 80);
        assert_eq!(result.unwrap_err(), "Pitch analysis cancelled");
        assert_eq!(wave.samples, original);
    }
}
