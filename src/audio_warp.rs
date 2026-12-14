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
pub const MAX_WARP_MARKERS: usize = 24;
const MIN_SEGMENT_SECONDS: f64 = 0.04;

#[derive(Clone, Copy, Debug, PartialEq)]
#[derive(serde::Deserialize)]
pub struct WarpMarker {
    pub source_seconds: f64,
    pub target_beats: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct WarpAnchor {
    source_seconds: f64,
    output_fraction: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WarpSource {
    pub path: String,
    pub offset_seconds: f64,
    pub duration_seconds: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    anchors: Vec<WarpAnchor>,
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
        let mut previous = [0.0, 0.0];
        if self.anchors.len() > MAX_WARP_MARKERS
            || self.anchors.iter().any(|anchor| {
                let valid = anchor.source_seconds > previous[0]
                    && anchor.source_seconds < self.duration_seconds
                    && anchor.output_fraction > previous[1]
                    && anchor.output_fraction < 1.0;
                previous = [anchor.source_seconds, anchor.output_fraction];
                !valid
            })
        {
            return Err("Invalid tempo-fit marker positions".into());
        }
        Ok(())
    }

    fn translate(&self, position: f64, source_to_output: bool) -> f64 {
        let pair = |point: WarpAnchor| {
            if source_to_output {
                [point.source_seconds, point.output_fraction]
            } else {
                [point.output_fraction, point.source_seconds]
            }
        };
        let index = self
            .anchors
            .partition_point(|anchor| pair(*anchor)[0] <= position);
        let [left, start] = index
            .checked_sub(1)
            .map_or([0.0; 2], |i| pair(self.anchors[i]));
        let [right, end] = self
            .anchors
            .get(index)
            .copied()
            .map(pair)
            .unwrap_or_else(|| {
                pair(WarpAnchor {
                    source_seconds: self.duration_seconds,
                    output_fraction: 1.0,
                })
            });
        start + (position - left) / (right - left) * (end - start)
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
    playback_duration: f64,
    prior_warp: Option<WarpSource>,
    source: WarpSource,
    markers: Vec<WarpMarker>,
    target_seconds: f64,
}

impl WarpRequest {
    pub fn new(project: &Project, clip_id: Uuid, target_beats: f64) -> Result<Self, String> {
        Self::with_markers(project, clip_id, target_beats, Vec::new())
    }

    pub fn with_markers(
        project: &Project,
        clip_id: Uuid,
        target_beats: f64,
        markers: Vec<WarpMarker>,
    ) -> Result<Self, String> {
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
        let mut source = original_window(project, clip)?;
        source.anchors = markers
            .iter()
            .map(|marker| WarpAnchor {
                source_seconds: marker.source_seconds,
                output_fraction: project
                    .seconds_between(clip.start_beat, clip.start_beat + marker.target_beats)
                    / target_seconds,
            })
            .collect();
        source.validate()?;
        if !(0.04..=MAX_SECONDS).contains(&source.duration_seconds)
            || !(0.04..=MAX_SECONDS).contains(&target_seconds)
        {
            return Err(
                "Tempo fit supports clips and destinations from 40 ms to two minutes".into(),
            );
        }
        let mut previous = [0.0, 0.0];
        for anchor in source.anchors.iter().copied().chain([WarpAnchor {
            source_seconds: source.duration_seconds,
            output_fraction: 1.0,
        }]) {
            let input = anchor.source_seconds - previous[0];
            let output = (anchor.output_fraction - previous[1]) * target_seconds;
            if input < MIN_SEGMENT_SECONDS
                || output < MIN_SEGMENT_SECONDS
                || !RATIO.contains(&(output / input))
            {
                return Err("Keep each warp segment at least 40 ms and between 0.5× and 2× its original length".into());
            }
            previous = [anchor.source_seconds, anchor.output_fraction];
        }
        Ok(Self {
            project_id: project.id,
            clip_id,
            target_beats,
            authored_start: clip.start_beat,
            playback_path: path.clone(),
            playback_span,
            playback_duration: *source_duration_seconds,
            prior_warp: clip.warp_source.clone(),
            source,
            markers,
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
        let mut fitted = WaveData {
            samples: Vec::with_capacity(frames),
            sample_rate: wave.sample_rate,
        };
        let mut input_start = 0;
        let mut output_start = 0;
        for anchor in &self.source.anchors {
            let input_end = (anchor.source_seconds * f64::from(wave.sample_rate)).round() as usize;
            let output_end = (anchor.output_fraction * frames as f64).round() as usize;
            fitted.samples.extend(stretch(
                &wave.samples[input_start..input_end],
                wave.sample_rate,
                output_end - output_start,
                cancelled,
            )?);
            input_start = input_end;
            output_start = output_end;
        }
        fitted.samples.extend(stretch(
            &wave.samples[input_start..],
            wave.sample_rate,
            frames - output_start,
            cancelled,
        )?);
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
        if WarpRequest::with_markers(
            project,
            self.request.clip_id,
            self.request.target_beats,
            self.request.markers.clone(),
        )
        .as_ref()
            != Ok(&self.request)
        {
            return Err(
                "The clip or tempo changed while fitting. Try again on the current version.".into(),
            );
        }
        let clip = project.find_clip_mut(self.request.clip_id).unwrap();
        let [start, _] = self.request.playback_span;
        let map = |seconds: f64| {
            let original = self
                .request
                .prior_warp
                .as_ref()
                .map_or(seconds - start, |prior| {
                    prior.offset_seconds
                        + prior.translate(seconds / self.request.playback_duration, false)
                        - self.request.source.offset_seconds
                });
            self.request.source.translate(original, true) * self.request.target_seconds
        };
        let move_fade = |fade: ClipFade| ClipFade {
            start_seconds: map(fade.start_seconds),
            end_seconds: map(fade.end_seconds),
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

fn original_window(project: &Project, clip: &crate::model::Clip) -> Result<WarpSource, String> {
    let ClipContent::Audio {
        path,
        source_duration_seconds,
        ..
    } = &clip.content
    else {
        return Err("Tempo fit requires an audio clip".into());
    };
    let [start, end] = project.clip_audio_span(clip);
    let (path, offset_seconds, duration_seconds) = if let Some(prior) = &clip.warp_source {
        if *source_duration_seconds <= 0.0 {
            return Err("The warped WAV is missing its duration".into());
        }
        let at = |seconds: f64| {
            prior.translate((seconds / source_duration_seconds).clamp(0.0, 1.0), false)
        };
        let from = at(start);
        (
            prior.path.clone(),
            prior.offset_seconds + from,
            at(end) - from,
        )
    } else {
        (path.clone(), start, end - start)
    };
    let source = WarpSource {
        path,
        offset_seconds,
        duration_seconds,
        anchors: Vec::new(),
    };
    source.validate()?;
    Ok(source)
}

/// Recover the interior anchors that are still inside the visible source window.
pub fn editable_markers(
    project: &Project,
    clip: &crate::model::Clip,
    target_beats: f64,
) -> Result<(f64, Vec<WarpMarker>), String> {
    let window = original_window(project, clip)?;
    let [start, end] = project.clip_audio_span(clip);
    let ClipContent::Audio {
        source_duration_seconds,
        ..
    } = clip.content
    else {
        unreachable!()
    };
    let mut markers = Vec::new();
    if let Some(prior) = &clip.warp_source {
        for anchor in &prior.anchors {
            let seconds = anchor.output_fraction * source_duration_seconds;
            if seconds > start && seconds < end {
                let beat =
                    project.advance_beats(clip.start_beat, seconds - start) - clip.start_beat;
                markers.push(WarpMarker {
                    source_seconds: prior.offset_seconds + anchor.source_seconds
                        - window.offset_seconds,
                    target_beats: beat * target_beats / clip.length_beats,
                });
            }
        }
    }
    Ok((window.duration_seconds, markers))
}

pub fn snap_marker(
    project: &Project,
    directory: &Path,
    clip_id: Uuid,
    seconds: f64,
) -> Result<f64, String> {
    let clip = project
        .find_clip(clip_id)
        .ok_or("The audio clip is no longer available")?;
    let window = original_window(project, clip)?;
    if !seconds.is_finite() || seconds <= 0.0 || seconds >= window.duration_seconds {
        return Err("Place the marker inside the source audio before snapping".into());
    }
    let start = (seconds - 0.090).max(0.0);
    let end = (seconds + 0.090).min(window.duration_seconds);
    let path = Project::resolve_audio_path(&window.path, directory);
    let wave = load_wave_window(&path, Some((window.offset_seconds + start, end - start)))?;
    find_onset(&wave, seconds - start)
        .map(|onset| onset + start)
        .ok_or_else(|| "No clear transient within 75 ms of this marker".into())
}

fn find_onset(wave: &WaveData, near: f64) -> Option<f64> {
    let rate = f64::from(wave.sample_rate);
    let hop = (wave.sample_rate as usize / 1000).max(1);
    let energy: Vec<_> = wave
        .samples
        .chunks_exact(hop)
        .map(|chunk| {
            let sum: f32 = chunk.iter().flatten().map(|sample| sample * sample).sum();
            (sum / (hop * 2) as f32).sqrt()
        })
        .collect();
    let peak = energy.iter().copied().fold(0.0_f32, f32::max);
    (4..energy.len().saturating_sub(2))
        .filter_map(|index| {
            let time = index as f64 * hop as f64 / rate;
            let distance = (time - near).abs();
            let before = energy[index - 4..index].iter().sum::<f32>() * 0.25;
            let after = energy[index..index + 3].iter().sum::<f32>() / 3.0;
            let rise = (after - before) * (1.0 - (distance / 0.095) as f32);
            (distance <= 0.075 && rise > (peak * 0.085).max(0.00008)).then_some((time, rise))
        })
        .max_by(|left, right| left.1.total_cmp(&right.1))
        .map(|(seconds, _)| seconds)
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

    #[test]
    fn marker_snaps_to_attack_pins_it_to_a_beat_and_maps_a_later_trim_to_the_source() {
        let directory = tempfile::tempdir().unwrap();
        let rate = 8_000;
        let original = directory.path().join("attack.wav");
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
            let value = if i >= rate / 2 && i < rate / 2 + 800 {
                15_000_i16
            } else {
                0_i16
            };
            writer.write_sample(value).unwrap();
        }
        writer.finalize().unwrap();
        let mut project = Project::new();
        project.bpm = 120.0;
        let track = project.add_track(TrackKind::Audio);
        let clip = project
            .add_recorded_audio(&original, track, 0.0, None)
            .unwrap();
        let attack = snap_marker(&project, directory.path(), clip, 0.53).unwrap();
        assert!((attack - 0.5).abs() <= 0.003, "{attack}");
        let request = WarpRequest::with_markers(
            &project,
            clip,
            2.0,
            vec![WarpMarker {
                source_seconds: attack,
                target_beats: 1.4,
            }],
        )
        .unwrap();
        request
            .prepare(directory.path(), &AtomicBool::new(false))
            .unwrap()
            .apply(&mut project)
            .unwrap();
        let checked = project.find_clip(clip).unwrap();
        let ClipContent::Audio { path, .. } = &checked.content else {
            panic!("Expected warped WAV")
        };
        let wave = load_wave(directory.path().join(path)).unwrap();
        let first = wave
            .samples
            .iter()
            .position(|frame| frame[0] > 0.1)
            .unwrap();
        assert!((first as f64 / f64::from(rate) - 0.7).abs() < 0.006);
        let (_, restored) = editable_markers(&project, checked, 2.0).unwrap();
        assert!((restored[0].target_beats - 1.4).abs() < 1e-8);
        let checked = project.find_clip_mut(clip).unwrap();
        checked.source_offset_beats = 1.4;
        checked.length_beats = 0.6;
        let repeat = WarpRequest::new(&project, clip, 0.9).unwrap();
        assert!((repeat.source.offset_seconds - attack).abs() < 1e-8);
    }
}
