//! Explicit residual take-placement correction, independent of capture clocks.
use crate::tempo::TempoTimeline;

pub const MAX_OFFSET_MS: f64 = 500.0;

pub fn validate_offset(offset_ms: f64) -> Result<(), String> {
    if !offset_ms.is_finite() || offset_ms.abs() > MAX_OFFSET_MS {
        return Err("Recording offset must be between -500 and 500 ms".into());
    }
    Ok(())
}

#[derive(Clone, Copy, Debug)]
pub struct RecordingPlacement {
    pub start_beat: f64,
    pub length_beats: f64,
    pub source_offset_beats: f64,
}

/// Positive residual offset advances the take. At song zero, hide only the
/// out-of-timeline prefix through the source offset; never rewrite the WAV.
pub fn placement(
    timing: &TempoTimeline,
    base_bpm: f64,
    start_beat: f64,
    duration_seconds: f64,
    offset_ms: f64,
) -> Result<RecordingPlacement, String> {
    validate_offset(offset_ms)?;
    crate::tempo::validate_bpm(base_bpm)?;
    if !start_beat.is_finite() || start_beat < 0.0 {
        return Err("Recording start must be finite and nonnegative".into());
    }
    if !duration_seconds.is_finite() || duration_seconds <= 0.0 {
        return Err("Recording contains no playable audio".into());
    }
    let corrected_seconds = timing.seconds_at_beat(start_beat) - offset_ms / 1000.0;
    let hidden_seconds = (-corrected_seconds).max(0.0);
    let playable_seconds = duration_seconds - hidden_seconds;
    if playable_seconds <= 0.0 {
        return Err(
            "Recording offset places the entire take before song zero; WAV is retained".into(),
        );
    }
    let corrected_beat = timing.beat_at_seconds(corrected_seconds.max(0.0));
    Ok(RecordingPlacement {
        start_beat: corrected_beat,
        length_beats: timing.advance_beats(corrected_beat, playable_seconds) - corrected_beat,
        source_offset_beats: hidden_seconds * base_bpm / 60.0,
    })
}

/// Result of a hardware/driver round-trip loopback latency measurement.
#[derive(Clone, Debug, PartialEq)]
pub struct LoopbackMeasurement {
    /// Measured wall-clock audio round-trip from ring-buffer playback exit to capture timestamp (ms).
    pub total_round_trip_ms: f64,
    /// Recommended residual placement offset (ms) relative to driver-reported latency:
    /// positive moves future takes earlier, matching [`placement`].
    pub recommended_offset_ms: f64,
    pub peak_correlation: f32,
    pub snr_db: f32,
    pub channel_label: &'static str,
    pub sample_rate: u32,
}

/// Deterministic, zero-DC, cosine-tapered pseudorandom probe burst (~11–21 ms)
/// suitable for cross-correlation round-trip latency measurement.
pub fn generate_loopback_probe_pulse(sample_rate: u32) -> Vec<f32> {
    let rate = sample_rate.max(8_000) as usize;
    let len = (rate / 80).clamp(256, 1536);
    let mut state = 0xACE1_9D37_u32;
    let mut raw = Vec::with_capacity(len);
    let mut mean = 0.0_f64;
    for _ in 0..len {
        // 32-bit xorshift PRNG for crisp white-like autocorrelation peak.
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        let bit = if state & 1 == 0 { 1.0_f32 } else { -1.0_f32 };
        mean += f64::from(bit);
        raw.push(bit);
    }
    mean /= len as f64;
    let fade = (len / 12).clamp(16, 48);
    let amplitude = 0.35_f32;
    for (idx, sample) in raw.iter_mut().enumerate() {
        let mut win = 1.0_f32;
        if idx < fade {
            let phase = (idx as f32 + 0.5) / fade as f32;
            win = 0.5 - 0.5 * (std::f32::consts::PI * phase).cos();
        } else if idx >= len - fade {
            let rem = len - 1 - idx;
            let phase = (rem as f32 + 0.5) / fade as f32;
            win = 0.5 - 0.5 * (std::f32::consts::PI * phase).cos();
        }
        *sample = (*sample - mean as f32) * win * amplitude;
    }
    raw
}

fn signed_duration_ms(target: std::time::Instant, reference: std::time::Instant) -> f64 {
    if target >= reference {
        target.duration_since(reference).as_secs_f64() * 1000.0
    } else {
        -(reference.duration_since(target).as_secs_f64() * 1000.0)
    }
}

fn evaluate_channel_correlation(
    samples: &[f32],
    probe: &[f32],
    ref_energy: f64,
    label: &'static str,
) -> Option<(f64, f32, f32, &'static str)> {
    let n = probe.len();
    let max_k = samples.len().checked_sub(n)?;
    let mut prefix_sq = Vec::with_capacity(samples.len() + 1);
    prefix_sq.push(0.0_f64);
    let mut acc = 0.0_f64;
    for &s in samples {
        acc += f64::from(s) * f64::from(s);
        prefix_sq.push(acc);
    }
    let min_win_energy = (1.5e-3_f64 * 1.5e-3_f64) * n as f64;
    let mut corr_signed = vec![0.0_f32; max_k + 1];
    let mut best_k = 0usize;
    let mut best_r = 0.0_f32;
    let mut best_rms = 0.0_f32;
    for k in 0..=max_k {
        let win_energy = (prefix_sq[k + n] - prefix_sq[k]).max(0.0);
        if win_energy < min_win_energy {
            continue;
        }
        let mut dot = 0.0_f64;
        for (a, &p) in samples[k..k + n].iter().zip(probe.iter()) {
            dot += f64::from(*a) * f64::from(p);
        }
        let r = (dot / (win_energy * ref_energy).sqrt()) as f32;
        corr_signed[k] = r;
        let abs_r = r.abs();
        if abs_r > best_r {
            best_r = abs_r;
            best_k = k;
            best_rms = (win_energy / n as f64).sqrt() as f32;
        }
    }
    if best_r < 0.01 || best_rms < 1.5e-3 {
        return None;
    }
    // Check both polarities in case interface inverts phase; prefer positive peak match,
    // wait — polarity reversal shouldn't silently happen or maybe preamps invert polarity,
    // so track signed peak sign for quadratic interpolation!
    let sign = if corr_signed[best_k] < 0.0 { -1.0 } else { 1.0 };
    let frac = if best_k > 0 && best_k < max_k {
        let y0 = f64::from(corr_signed[best_k - 1] * sign);
        let y1 = f64::from(corr_signed[best_k] * sign);
        let y2 = f64::from(corr_signed[best_k + 1] * sign);
        let denom = y0 - 2.0 * y1 + y2;
        if denom < -1e-9 {
            (0.5 * (y0 - y2) / denom).clamp(-0.5, 0.5)
        } else {
            0.0
        }
    } else {
        0.0
    };
    let guard = (n / 4).max(8);
    let mut off_sum = 0.0_f64;
    let mut off_count = 0usize;
    for (k, &r) in corr_signed.iter().enumerate() {
        if k.abs_diff(best_k) > guard {
            let v = f64::from(r);
            off_sum += v * v;
            off_count += 1;
        }
    }
    let off_rms = if off_count > 0 {
        (off_sum / off_count as f64).sqrt()
    } else {
        0.0
    };
    let snr_db = 20.0 * (f64::from(best_r) / off_rms.max(1e-6)).log10();
    Some((best_k as f64 + frac, best_r, snr_db as f32, label))
}

/// Cross-correlate a captured stereo buffer against `probe`, selecting the clearest
/// loopback channel (`Input L`, `Input R`, or `Stereo (L+R)`) and rejecting noise or hum.
pub fn correlate_loopback_probe(
    recorded: &[[f32; 2]],
    probe: &[f32],
) -> Result<(f64, f32, f32, &'static str), String> {
    if probe.is_empty() || recorded.len() <= probe.len() + 4 {
        return Err("Loopback capture buffer is too short to contain the calibration pulse.".into());
    }
    let ref_energy: f64 = probe.iter().map(|&p| f64::from(p) * f64::from(p)).sum();
    if !ref_energy.is_finite() || ref_energy <= 1e-6 {
        return Err("Invalid loopback calibration reference pulse.".into());
    }
    let left: Vec<f32> = recorded.iter().map(|f| f[0]).collect();
    let right: Vec<f32> = recorded.iter().map(|f| f[1]).collect();
    let mono: Vec<f32> = recorded.iter().map(|f| (f[0] + f[1]) * 0.5).collect();
    let best = [
        evaluate_channel_correlation(&left, probe, ref_energy, "Input L"),
        evaluate_channel_correlation(&right, probe, ref_energy, "Input R"),
        evaluate_channel_correlation(&mono, probe, ref_energy, "Stereo (L+R)"),
    ]
    .into_iter()
    .flatten()
    .max_by(|a, b| a.1.total_cmp(&b.1).then(a.2.total_cmp(&b.2)));
    let Some((exact_idx, peak_r, snr_db, label)) = best else {
        return Err(
            "No loopback signal detected above noise floor. Connect output to input with a loopback cable and check input gain."
                .into(),
        );
    };
    if peak_r < 0.45 || snr_db < 9.0 {
        return Err(format!(
            "No clear loopback pulse found (correlation {:.2}, SNR {:.1} dB). Check loopback cable routing and avoid microphone bleed.",
            peak_r, snr_db
        ));
    }
    Ok((exact_idx, peak_r, snr_db, label))
}

/// Measure round-trip latency and recommended placement offset from timestamped loopback capture.
pub fn measure_loopback_round_trip(
    recorded: &[[f32; 2]],
    frame_instants: &[std::time::Instant],
    reference_play_at: std::time::Instant,
    expected_audible_at: std::time::Instant,
    probe: &[f32],
    sample_rate: u32,
) -> Result<LoopbackMeasurement, String> {
    if recorded.len() != frame_instants.len() || recorded.is_empty() {
        return Err("Loopback capture frame timestamps do not match captured audio.".into());
    }
    let rate = sample_rate.max(8_000);
    let (exact_idx, peak_correlation, snr_db, channel_label) =
        correlate_loopback_probe(recorded, probe)?;
    let idx0 = (exact_idx.floor() as usize).min(frame_instants.len() - 1);
    let frac = (exact_idx - idx0 as f64).clamp(0.0, 1.0);
    let t_peak = frame_instants[idx0]
        + std::time::Duration::from_secs_f64(frac / f64::from(rate));
    let total_round_trip_ms = signed_duration_ms(t_peak, reference_play_at);
    let recommended_offset_ms = signed_duration_ms(t_peak, expected_audible_at);
    validate_offset(recommended_offset_ms).map_err(|_| {
        format!(
            "Measured loopback offset ({recommended_offset_ms:+.1} ms) exceeds +/-{MAX_OFFSET_MS:.0} ms safe limit; check audio driver settings."
        )
    })?;
    Ok(LoopbackMeasurement {
        total_round_trip_ms,
        recommended_offset_ms,
        peak_correlation,
        snr_db,
        channel_label,
        sample_rate: rate,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tempo::{TempoCurve, TempoPoint};

    #[test]
    fn residual_offset_uses_seconds_across_tempo_changes_in_both_directions() {
        let timing =
            TempoTimeline::new(120.0, &[TempoPoint::new(4.0, 60.0, TempoCurve::Step)]).unwrap();
        for offset in [-150.0, 0.0, 150.0] {
            let adjusted = placement(&timing, 120.0, 4.05, 1.2, offset).unwrap();
            assert!(
                (timing.seconds_at_beat(adjusted.start_beat)
                    - (timing.seconds_at_beat(4.05) - offset / 1000.0))
                    .abs()
                    < 1e-9
            );
            assert!(
                (timing.seconds_between(
                    adjusted.start_beat,
                    adjusted.start_beat + adjusted.length_beats
                ) - 1.2)
                    .abs()
                    < 1e-9
            );
            assert_eq!(adjusted.source_offset_beats, 0.0);
        }
    }

    #[test]
    fn song_zero_crops_only_metadata_and_invalid_offsets_are_rejected() {
        let timing = TempoTimeline::new(120.0, &[]).unwrap();
        let adjusted = placement(&timing, 120.0, 0.0, 1.0, 100.0).unwrap();
        assert_eq!(adjusted.start_beat, 0.0);
        assert!((adjusted.source_offset_beats - 0.2).abs() < 1e-9);
        assert!((adjusted.length_beats - 1.8).abs() < 1e-9);
        assert!(placement(&timing, 120.0, 0.0, 0.05, 100.0).is_err());
        for offset in [f64::NAN, f64::INFINITY, -501.0, 501.0] {
            assert!(placement(&timing, 120.0, 4.0, 1.0, offset).is_err());
        }
    }

    #[test]
    fn corrected_take_export_and_save_retain_original_wav_and_play_the_right_prefix() {
        use crate::model::{Project, TrackKind, load_wave};
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("captured.wav");
        let mut writer = hound::WavWriter::create(
            &source,
            hound::WavSpec {
                channels: 1,
                sample_rate: 48000,
                bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float,
            },
        )
        .unwrap();
        for frame in 0..48000 {
            writer
                .write_sample(if frame == 9600 { 0.5_f32 } else { 0.0 })
                .unwrap();
        }
        writer.finalize().unwrap();
        let bytes = std::fs::read(&source).unwrap();
        let mut project = Project::new();
        project.master_gain = 1.0;
        let track = project.add_track(TrackKind::Audio);
        project.find_track_mut(track).unwrap().gain = 1.0;
        let clip = project
            .add_recorded_audio_with_offset(&source, track, 0.0, None, 100.0)
            .unwrap();
        assert!((project.find_clip(clip).unwrap().source_offset_beats - 0.2).abs() < 1e-9);
        let saved = directory.path().join("corrected.noctave");
        project.save(&saved).unwrap();
        let restored = Project::load(&saved).unwrap();
        assert_eq!(restored.find_clip(clip).unwrap().source_offset_beats, 0.2);
        let output = directory.path().join("corrected.wav");
        crate::audio::export_wav(&restored, directory.path(), &output, 48000).unwrap();
        let rendered = load_wave(&output).unwrap();
        let onset = rendered
            .samples
            .iter()
            .position(|frame| frame[0].abs() > 1e-4)
            .unwrap();
        assert!(onset.abs_diff(4800) <= 1, "corrected impulse at {onset}");
        assert_eq!(std::fs::read(&source).unwrap(), bytes);
    }

    #[test]
    fn loopback_probe_correlation_recovers_exact_delay_and_rejects_noise_or_hum() {
        let rate = 48_000_u32;
        let probe = generate_loopback_probe_pulse(rate);
        assert!(probe.len() >= 256);
        let mut buf = vec![[0.0_f32; 2]; 24_000];
        let delay_samples = 612;
        for (i, &p) in probe.iter().enumerate() {
            buf[delay_samples + i][1] = p * 0.7;
            // Mild background noise on L/R
            buf[i][0] = ((i % 7) as f32 - 3.0) * 1e-4;
        }
        let (idx, corr, snr, label) = correlate_loopback_probe(&buf, &probe).unwrap();
        assert!((idx - delay_samples as f64).abs() < 0.05, "idx={idx}");
        assert!(corr > 0.9, "corr={corr}");
        assert!(snr > 12.0, "snr={snr}");
        assert_eq!(label, "Input R");

        // Measure signed round-trip & offset relative to driver expectations
        let t0 = std::time::Instant::now();
        let instants: Vec<_> = (0..buf.len())
            .map(|i| t0 + std::time::Duration::from_secs_f64(i as f64 / f64::from(rate)))
            .collect();
        let ref_play = t0 + std::time::Duration::from_millis(5);
        let expected_audible = ref_play + std::time::Duration::from_millis(2); // expected @ 7.0ms
        let m = measure_loopback_round_trip(
            &buf,
            &instants,
            ref_play,
            expected_audible,
            &probe,
            rate,
        )
        .unwrap();
        // True pulse peak arrives at 612 / 48000 = 12.75 ms from t0
        // Round trip from ref_play (5 ms) = +7.75 ms
        // Residual offset relative to expected_audible (7 ms) = +5.75 ms
        assert!((m.total_round_trip_ms - 7.75).abs() < 0.05, "{m:?}");
        assert!((m.recommended_offset_ms - 5.75).abs() < 0.05, "{m:?}");

        // Reject silent / pure noise buffer
        let silent = vec![[1e-5_f32; 2]; 12_000];
        assert!(correlate_loopback_probe(&silent, &probe).is_err());

        // Reject continuous periodic hum / sine wave
        let hum: Vec<[f32; 2]> = (0..12_000)
            .map(|i| {
                let s = (i as f32 * 0.1).sin() * 0.4;
                [s, s]
            })
            .collect();
        assert!(correlate_loopback_probe(&hum, &probe).is_err());
    }
}
