use crate::mix_assistant::{self, ReferenceProfile};
use crate::model::{Project, load_wave_window};
use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

const MAX_SECONDS: f64 = 30.0;
const HEADROOM_DBTP: f32 = -1.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReferenceSide {
    Mix,
    Reference,
}

impl ReferenceSide {
    pub fn other(self) -> Self {
        match self {
            Self::Mix => Self::Reference,
            Self::Reference => Self::Mix,
        }
    }
}

pub struct ReferenceAudition {
    pub playback: SampleAudition,
    pub loudness_lufs: f32,
}

/// Isolated playback on the device sample clock. Reference comparisons loop
/// two streams on that same clock so switching sides never restarts playback.
pub struct SampleAudition {
    primary: Vec<[f32; 2]>,
    alternate: Option<Vec<[f32; 2]>>,
    pub sample_rate: u32,
    cursor: usize,
    blend: f32,
    side: ReferenceSide,
}

impl ReferenceAudition {
    pub fn prepare(
        project: &Project,
        directory: &Path,
        reference: &ReferenceProfile,
        range: [f64; 2],
        rate: u32,
        cancelled: &AtomicBool,
    ) -> Result<Self, String> {
        if cancelled.load(Ordering::Relaxed) {
            return Err("Reference comparison cancelled".into());
        }
        reference.validate()?;
        if !(8_000..=192_000).contains(&rate)
            || range.iter().any(|beat| !beat.is_finite())
            || range[0] < 0.0
        {
            return Err(
                "Reference audition requires a valid device rate and timeline range".into(),
            );
        }
        let path = reference
            .source_path
            .as_deref()
            .ok_or("Choose the reference file again to audition it")?;
        let path = Project::resolve_audio_path(path, directory);
        let start = project.seconds_at_beat(range[0]);
        let end = project.seconds_at_beat(range[1]);
        let seconds = (end - start)
            .min(reference.duration_seconds)
            .min(MAX_SECONDS);
        if !seconds.is_finite() || seconds < 0.4 {
            return Err("Compare at least 0.4 seconds of mix and reference audio".into());
        }
        let reference_wave = if let Some(offset) = reference.source_offset_seconds {
            load_wave_window(&path, Some((offset, seconds)))?
        } else {
            let mut wave = mix_assistant::load_reference_wave(&path)?;
            let actual = wave.samples.len() as f64 / f64::from(wave.sample_rate);
            if (actual - reference.duration_seconds).abs() > 0.05 {
                return Err(
                    "Reference source or clip range changed. Load the reference again.".into(),
                );
            }
            wave.samples
                .truncate((seconds * f64::from(wave.sample_rate)).ceil() as usize);
            wave
        };
        let mut reference_audio = mix_assistant::resample_stereo(
            &reference_wave.samples,
            reference_wave.sample_rate,
            rate,
        );
        let end = start + seconds;
        let frames = ((end * f64::from(rate)).ceil() - (start * f64::from(rate)).ceil()) as usize;
        reference_audio.truncate(frames);
        let mut mix = Vec::with_capacity(reference_audio.len());
        crate::audio::analyze_mix_audio(
            project,
            directory,
            [range[0], project.beat_at_seconds(end)],
            rate,
            cancelled,
            |track, _, block| {
                if track.is_none() {
                    let remaining = reference_audio.len().saturating_sub(mix.len());
                    mix.extend_from_slice(&block[..block.len().min(remaining)]);
                }
            },
        )?;
        reference_audio.truncate(mix.len());
        Self::match_levels(mix, reference_audio, rate)
    }

    fn match_levels(
        mut mix: Vec<[f32; 2]>,
        mut reference: Vec<[f32; 2]>,
        rate: u32,
    ) -> Result<Self, String> {
        let measure = |name, samples: &[[f32; 2]]| -> Result<(f32, f32), String> {
            let (metrics, peak) = mix_assistant::measure_reference(samples, rate)?;
            let loudness = metrics
                .loudness_lufs
                .ok_or_else(|| format!("{name} is silent"))?;
            let peak = peak.ok_or_else(|| format!("{name} has no measurable peak"))?;
            Ok((loudness, peak))
        };
        let a = measure("Mix", &mix)?;
        let b = measure("Reference", &reference)?;
        // Use attenuation for both sides so switching cannot clip a hot reference.
        let loudness_lufs =
            a.0.min(b.0)
                .min(a.0 + HEADROOM_DBTP - a.1)
                .min(b.0 + HEADROOM_DBTP - b.1);
        for (samples, measured) in [(&mut mix, a.0), (&mut reference, b.0)] {
            let gain = 10.0_f32.powf((loudness_lufs - measured) / 20.0);
            for frame in samples {
                *frame = frame.map(|sample| sample * gain);
            }
        }
        Ok(Self {
            playback: SampleAudition {
                primary: mix,
                alternate: Some(reference),
                sample_rate: rate,
                cursor: 0,
                blend: 0.0,
                side: ReferenceSide::Mix,
            },
            loudness_lufs,
        })
    }
}

impl SampleAudition {
    pub(crate) fn single(samples: Vec<[f32; 2]>, sample_rate: u32) -> Result<Self, String> {
        if samples.is_empty() || sample_rate == 0 {
            return Err("The preview contains no audio".into());
        }
        Ok(Self {
            primary: samples,
            alternate: None,
            sample_rate,
            cursor: 0,
            blend: 0.0,
            side: ReferenceSide::Mix,
        })
    }

    pub(super) fn select(&mut self, side: ReferenceSide) {
        self.side = side;
    }

    pub(super) fn render(&mut self, output: &mut [[f32; 2]]) -> bool {
        let ramp = (self.sample_rate as usize / 200).max(1);
        let target = if self.side == ReferenceSide::Mix {
            0.0
        } else {
            1.0
        };
        let length = self.primary.len();
        let was_playing = self.cursor < length;
        for frame in output {
            if self.cursor == length {
                *frame = [0.0; 2];
                continue;
            }
            let a = self.primary[self.cursor];
            let edge = self.cursor.min(length - 1 - self.cursor).min(ramp) as f32 / ramp as f32;
            *frame = if let Some(alternate) = &self.alternate {
                let b = alternate[self.cursor];
                self.blend += (target - self.blend).clamp(-1.0 / ramp as f32, 1.0 / ramp as f32);
                [0, 1].map(|ch| edge * (a[ch] + self.blend * (b[ch] - a[ch])))
            } else {
                a.map(|sample| edge * sample)
            };
            self.cursor += 1;
            if self.cursor == length && self.alternate.is_some() {
                self.cursor = 0;
            }
        }
        was_playing && self.cursor == length
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unequal_sources_match_lufs_and_switch_on_the_same_sample_clock() {
        let rate = 48_000;
        let sine = |level: f32, frequency: f32| {
            (0..rate)
                .map(|i| {
                    let phase = i as f32 / rate as f32 * frequency * std::f32::consts::TAU;
                    [level * phase.sin(); 2]
                })
                .collect()
        };
        let mut compare =
            ReferenceAudition::match_levels(sine(1.0, 330.0), sine(0.2, 503.0), rate).unwrap();
        let alternate = compare.playback.alternate.as_ref().unwrap();
        for samples in [&compare.playback.primary, alternate] {
            let (metrics, peak) = mix_assistant::measure_reference(samples, rate).unwrap();
            assert!((metrics.loudness_lufs.unwrap() - compare.loudness_lufs).abs() < 0.02);
            assert!(peak.unwrap() <= HEADROOM_DBTP + 1e-3);
        }
        let mut first = [[0.0; 2]; 333];
        compare.playback.render(&mut first);
        compare.playback.select(ReferenceSide::Reference);
        let mut second = [[0.0; 2]; 511];
        compare.playback.render(&mut second);
        assert_eq!(compare.playback.cursor, first.len() + second.len());
        assert!((second[510][0] - compare.playback.alternate.as_ref().unwrap()[843][0]).abs() < 1e-6);
        assert!((second[0][0] - first[332][0]).abs() < 0.03);
    }
}
