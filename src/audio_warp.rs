use crate::clip_audio::ClipFade;
use crate::model::{ClipContent, Project, WaveData, load_wave_window};
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use uuid::Uuid;

const MAX_SECONDS: f64 = 120.0;
const RATIO: std::ops::RangeInclusive<f64> = 0.5..=2.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WarpSource {
    pub path: String,
    pub offset_seconds: f64,
    pub duration_seconds: f64,
}

impl WarpSource {
    pub(crate) fn validate(&self) -> Result<(), String> {
        if self.path.is_empty()
            || !self.offset_seconds.is_finite()
            || self.offset_seconds < 0.0
            || !self.duration_seconds.is_finite()
            || self.duration_seconds <= 0.0
        {
            return Err("Invalid original source for a tempo-fitted clip".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct WarpRequest {
    pub project_id: Uuid,
    pub clip_id: Uuid,
    pub target_beats: f64,
    authored_start: f64,
    playback_path: String,
    playback_span: [f64; 2],
    source: WarpSource,
    target_seconds: f64,
}

impl WarpRequest {
    pub fn new(project: &Project, clip_id: Uuid, target_beats: f64) -> Result<Self, String> {
        let clip = project
            .find_clip(clip_id)
            .ok_or("Select an audio clip to fit its tempo")?;
        let ClipContent::Audio {
            path,
            source_duration_seconds,
            ..
        } = &clip.content
        else {
            return Err("Tempo fit requires an audio clip".into());
        };
        if clip.locked {
            return Err("Unlock the clip before fitting its tempo".into());
        }
        if !target_beats.is_finite() || target_beats <= 0.0 {
            return Err("Enter a positive length in beats".into());
        }
        let target_seconds =
            project.seconds_between(clip.start_beat, clip.start_beat + target_beats);
        let playback_span = project.clip_audio_span(clip);
        let playback_duration = playback_span[1] - playback_span[0];
        let source = if let Some(original) = &clip.warp_source {
            let scale = original.duration_seconds / source_duration_seconds;
            // A trim of the derived file identifies the corresponding window
            // of the original. Always fit from that source on repeated edits.
            let start = playback_span[0].clamp(0.0, *source_duration_seconds);
            let end = playback_span[1].clamp(start, *source_duration_seconds);
            WarpSource {
                path: original.path.clone(),
                offset_seconds: original.offset_seconds + start * scale,
                duration_seconds: (end - start) * scale,
            }
        } else {
            WarpSource {
                path: path.clone(),
                offset_seconds: playback_span[0],
                duration_seconds: playback_duration,
            }
        };
        source.validate()?;
        if !(0.04..=MAX_SECONDS).contains(&source.duration_seconds)
            || !(0.04..=MAX_SECONDS).contains(&target_seconds)
        {
            return Err(
                "Tempo fit supports clips and destinations from 40 ms to two minutes".into(),
            );
        }
        if !RATIO.contains(&(target_seconds / source.duration_seconds)) {
            return Err("Choose a length between 0.5× and 2× the original audio duration".into());
        }
        Ok(Self {
            project_id: project.id,
            clip_id,
            target_beats,
            authored_start: clip.start_beat,
            playback_path: path.clone(),
            playback_span,
            source,
            target_seconds,
        })
    }

    pub fn prepare(self, directory: &Path, cancelled: &AtomicBool) -> Result<PreparedWarp, String> {
        check_cancel(cancelled)?;
        let source = Project::resolve_audio_path(&self.source.path, directory);
        let rate = hound::WavReader::open(&source)
            .map_err(|error| format!("Cannot open tempo-fit source: {error}"))?
            .spec()
            .sample_rate;
        if !(8_000..=192_000).contains(&rate) {
            return Err("Tempo fit requires a WAV sample rate from 8 to 192 kHz".into());
        }
        let wave = load_wave_window(
            &source,
            Some((self.source.offset_seconds, self.source.duration_seconds)),
        )?;
        if (wave.duration_seconds() - self.source.duration_seconds).abs()
            > 1.5 / f64::from(wave.sample_rate)
        {
            return Err("The selected span extends beyond its source WAV".into());
        }
        let frames = (self.target_seconds * f64::from(wave.sample_rate)).round() as usize;
        let fitted = WaveData {
            samples: stretch(&wave.samples, wave.sample_rate, frames, cancelled)?,
            sample_rate: wave.sample_rate,
        };
        check_cancel(cancelled)?;
        let relative = format!("assets/audio/warp-{}.wav", Uuid::new_v4());
        let path = directory.join(&relative);
        fs::create_dir_all(path.parent().unwrap())
            .map_err(|error| format!("Cannot create tempo-fit asset folder: {error}"))?;
        let file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&path)
            .map_err(|error| format!("Cannot create tempo-fit WAV: {error}"))?;
        let prepared = PreparedWarp {
            request: self,
            content: ClipContent::Audio {
                path: relative,
                peaks: fitted.peaks(512),
                source_duration_seconds: fitted.duration_seconds(),
            },
            temporary: Some(path),
        };
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: fitted.sample_rate,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        };
        let mut writer =
            hound::WavWriter::new(BufWriter::new(file), spec).map_err(|error| error.to_string())?;
        for block in fitted.samples.chunks(8192) {
            check_cancel(cancelled)?;
            for &value in block.iter().flatten() {
                writer
                    .write_sample(value)
                    .map_err(|error| error.to_string())?;
            }
        }
        writer.finalize().map_err(|error| error.to_string())?;
        check_cancel(cancelled)?;
        Ok(prepared)
    }
}

pub struct PreparedWarp {
    request: WarpRequest,
    content: ClipContent,
    temporary: Option<PathBuf>,
}

impl PreparedWarp {
    pub fn apply(mut self, project: &mut Project) -> Result<(), String> {
        if WarpRequest::new(project, self.request.clip_id, self.request.target_beats).as_ref()
            != Ok(&self.request)
        {
            return Err(
                "The clip or tempo changed while fitting. Try again on the current version.".into(),
            );
        }
        let clip = project.find_clip_mut(self.request.clip_id).unwrap();
        let [start, end] = self.request.playback_span;
        let scale = self.request.target_seconds / (end - start);
        let move_fade = |fade: ClipFade| ClipFade {
            start_seconds: (fade.start_seconds - start) * scale,
            end_seconds: (fade.end_seconds - start) * scale,
        };
        let mut edit = clip.audio_edit;
        edit.fade_in = edit.fade_in.map(move_fade);
        edit.fade_out = edit.fade_out.map(move_fade);
        edit.validate()?;
        clip.audio_edit = edit;
        clip.content = self.content.clone();
        clip.warp_source = Some(self.request.source.clone());
        clip.source_offset_beats = 0.0;
        clip.length_beats = self.request.target_beats;
        self.temporary = None;
        Ok(())
    }
}

impl Drop for PreparedWarp {
    fn drop(&mut self) {
        if let Some(path) = &self.temporary {
            let _ = fs::remove_file(path);
        }
    }
}

fn check_cancel(cancelled: &AtomicBool) -> Result<(), String> {
    if cancelled.load(Ordering::Relaxed) {
        Err("Tempo fit cancelled".into())
    } else {
        Ok(())
    }
}

/// Waveform similarity overlap-add. The two channels share each grain offset
/// and window so correlated, wide and opposing stereo sources keep their phase.
fn stretch(
    input: &[[f32; 2]],
    rate: u32,
    frames: usize,
    cancelled: &AtomicBool,
) -> Result<Vec<[f32; 2]>, String> {
    let window = (rate as usize * 40 / 1000).min(input.len().min(frames) / 2);
    if window < 16 {
        return Err("Tempo fit needs a longer WAV selection".into());
    }
    if input.len() == frames {
        return Ok(input.to_vec());
    }
    let hop = window / 2;
    let radius = rate as usize * 15 / 1000;
    let stride = (rate as usize / 6000).max(1);
    let mut result = vec![[0.0; 2]; frames];
    result[..window].copy_from_slice(&input[..window]);
    let mut past_out = 0;
    let mut past_in = 0;
    let last_out = frames - window;
    let last_in = input.len() - window;
    while past_out < last_out {
        check_cancel(cancelled)?;
        let out = (past_out + hop).min(last_out);
        let overlap = window - (out - past_out);
        let expected = (out as f64 * last_in as f64 / last_out as f64).round() as usize;
        let start = expected
            .saturating_sub(radius)
            .max((past_in + 1).min(last_in))
            .min(last_in);
        let end = (expected + radius).min(last_in).max(start);
        let grain = if out == last_out {
            last_in
        } else {
            best_alignment(
                input,
                &result[out..out + overlap],
                start..=end,
                expected.clamp(start, end),
                stride,
            )
        };
        for i in 0..overlap {
            let phase = std::f32::consts::PI * i as f32 / (overlap - 1) as f32;
            let weight = 0.5 - 0.5 * phase.cos();
            let previous = result[out + i];
            let incoming = input[grain + i];
            result[out + i] =
                [0, 1].map(|ch| previous[ch] * (1.0 - weight) + incoming[ch] * weight);
        }
        result[out + overlap..out + window]
            .copy_from_slice(&input[grain + overlap..grain + window]);
        past_out = out;
        past_in = grain;
    }
    Ok(result)
}

fn best_alignment(
    input: &[[f32; 2]],
    overlap: &[[f32; 2]],
    search: std::ops::RangeInclusive<usize>,
    expected: usize,
    stride: usize,
) -> usize {
    let reach = (*search.end() - *search.start()).max(1) as f64;
    let score = |start: usize| {
        let (mut product, mut aa, mut bb) = (0.0, 0.0, 0.0);
        for i in (0..overlap.len()).step_by(stride) {
            for channel in 0..2 {
                let a = f64::from(overlap[i][channel]);
                let b = f64::from(input[start + i][channel]);
                product += a * b;
                aa += a * a;
                bb += b * b;
            }
        }
        let similarity = if aa * bb > 1e-20 {
            product / (aa * bb).sqrt()
        } else {
            0.0
        };
        similarity - 0.03 * start.abs_diff(expected) as f64 / reach
    };
    let mut best = expected;
    let mut best_score = score(expected);
    for start in search.clone().step_by(stride) {
        let value = score(start);
        if value > best_score {
            best = start;
            best_score = value;
        }
    }
    for start in
        best.saturating_sub(stride).max(*search.start())..=(best + stride).min(*search.end())
    {
        let value = score(start);
        if value > best_score {
            best = start;
            best_score = value;
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{TrackKind, load_wave};

    #[test]
    fn tempo_fit_changes_duration_while_preserving_a_low_note_and_stereo_phase() {
        let rate = 48_000;
        let frequency = 61.735;
        let wave: Vec<_> = (0..rate * 2)
            .map(|i| {
                let value = (std::f64::consts::TAU * frequency * f64::from(i) / f64::from(rate))
                    .sin() as f32
                    * 0.3;
                [value, -value * 0.75]
            })
            .collect();
        for frames in [60_000, 137_000] {
            let fitted = stretch(&wave, rate, frames, &AtomicBool::new(false)).unwrap();
            assert_eq!(fitted.len(), frames);
            assert!(
                fitted
                    .iter()
                    .all(|frame| (frame[0] * 0.75 + frame[1]).abs() < 1e-6)
            );
            let middle = &fitted[2400..frames - 2400];
            let cycles = middle
                .windows(2)
                .filter(|pair| pair[0][0] <= 0.0 && pair[1][0] > 0.0)
                .count();
            let measured = cycles as f64 * f64::from(rate) / middle.len() as f64;
            assert!(
                (measured - frequency).abs() < 1.7,
                "measured pitch {measured}"
            );
        }
    }

    #[test]
    fn tempo_fit_uses_the_original_source_again_after_portable_save_as() {
        let directory = tempfile::tempdir().unwrap();
        let original = directory.path().join("guitar.wav");
        let rate = 8_000;
        let mut writer = hound::WavWriter::create(
            &original,
            hound::WavSpec {
                channels: 1,
                sample_rate: rate,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )
        .unwrap();
        for i in 0..rate {
            let value = (std::f32::consts::TAU * 220.0 * i as f32 / rate as f32).sin() * 16_000.0;
            writer.write_sample(value as i16).unwrap();
        }
        writer.finalize().unwrap();
        let original_bytes = fs::read(&original).unwrap();
        let mut project = Project::new();
        let track = project.add_track(TrackKind::Audio);
        let clip = project
            .add_recorded_audio(&original, track, 0.0, None)
            .unwrap();
        let cancelled = AtomicBool::new(false);
        let first = WarpRequest::new(&project, clip, 3.0)
            .unwrap()
            .prepare(directory.path(), &cancelled)
            .unwrap();
        first.apply(&mut project).unwrap();
        let moved = tempfile::tempdir().unwrap();
        let file = moved.path().join("demo.noctave.json");
        project.save_as(&file, directory.path()).unwrap();
        let mut portable = Project::load(&file).unwrap();
        let refit = WarpRequest::new(&portable, clip, 1.5).unwrap();
        assert_eq!(refit.source.duration_seconds, 1.0);
        assert_eq!(
            fs::read(Project::resolve_audio_path(
                &refit.source.path,
                moved.path()
            ))
            .unwrap(),
            original_bytes
        );
        let result = refit.prepare(moved.path(), &cancelled).unwrap();
        result.apply(&mut portable).unwrap();
        let ClipContent::Audio { path, .. } = &portable.find_clip(clip).unwrap().content else {
            panic!("Expected WAV clip")
        };
        assert_eq!(
            load_wave(moved.path().join(path)).unwrap().samples.len(),
            6_000
        );
        assert_eq!(fs::read(original).unwrap(), original_bytes);
    }
}
