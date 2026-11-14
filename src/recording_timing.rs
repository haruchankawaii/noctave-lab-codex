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
}
