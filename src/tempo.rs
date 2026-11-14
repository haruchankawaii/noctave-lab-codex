//! Musical tempo automation. Linear curves interpolate BPM in beat space;
//! elapsed seconds use the analytic integral, rather than sampling the curve.
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const MIN_BPM: f64 = 20.0;
pub const MAX_BPM: f64 = 400.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TempoCurve {
    #[default]
    Step,
    Linear,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TempoPoint {
    #[serde(default = "Uuid::new_v4")]
    pub id: Uuid,
    pub beat: f64,
    pub bpm: f64,
    /// The curve leaving this point and ending at the following point.
    #[serde(default)]
    pub curve: TempoCurve,
}

impl TempoPoint {
    pub fn new(beat: f64, bpm: f64, curve: TempoCurve) -> Self {
        Self {
            id: Uuid::new_v4(),
            beat,
            bpm,
            curve,
        }
    }
}

pub fn validate(base_bpm: f64, points: &[TempoPoint]) -> Result<(), String> {
    validate_bpm(base_bpm)?;
    let mut previous = None;
    let mut ids = std::collections::HashSet::new();
    for point in points {
        validate_bpm(point.bpm)?;
        if !point.beat.is_finite() || point.beat < 0.0 {
            return Err("Tempo point beat must be finite and nonnegative".into());
        }
        if previous.is_some_and(|beat| point.beat <= beat) {
            return Err("Tempo points must be sorted with distinct beat positions".into());
        }
        if !ids.insert(point.id) {
            return Err("Duplicate tempo point identifier".into());
        }
        previous = Some(point.beat);
    }
    Ok(())
}

pub fn validate_bpm(bpm: f64) -> Result<(), String> {
    if !bpm.is_finite() || !(MIN_BPM..=MAX_BPM).contains(&bpm) {
        return Err("Tempo must be between 20 and 400 BPM".into());
    }
    Ok(())
}

#[derive(Clone, Copy, Debug)]
struct Segment {
    start: f64,
    end: f64,
    bpm: f64,
    slope: f64,
    seconds: f64,
}

impl Segment {
    fn elapsed(self, beats: f64) -> f64 {
        if self.slope.abs() * beats.abs() < self.bpm * 1e-12 {
            beats * (60.0 / self.bpm)
        } else {
            60.0 * (self.slope * beats / self.bpm).ln_1p() / self.slope
        }
    }

    fn beats(self, seconds: f64) -> f64 {
        if self.slope.abs() * seconds.abs() < 60.0 * 1e-12 {
            seconds * (self.bpm / 60.0)
        } else {
            self.bpm * (seconds * self.slope / 60.0).exp_m1() / self.slope
        }
    }
}

/// Precomputed timing for render/audio loops. Build once after a project edit.
#[derive(Clone, Debug)]
pub struct TempoTimeline {
    base_bpm: f64,
    segments: Vec<Segment>,
}

impl TempoTimeline {
    pub fn new(base_bpm: f64, points: &[TempoPoint]) -> Result<Self, String> {
        validate(base_bpm, points)?;
        let mut segments = Vec::with_capacity(points.len() + 1);
        let mut seconds = 0.0;
        let first_beat = points.first().map_or(f64::INFINITY, |point| point.beat);
        if first_beat > 0.0 {
            let segment = Segment {
                start: 0.0,
                end: first_beat,
                bpm: base_bpm,
                slope: 0.0,
                seconds,
            };
            if first_beat.is_finite() {
                seconds += segment.elapsed(first_beat);
                if !seconds.is_finite() {
                    return Err("Tempo timeline duration is outside the supported range".into());
                }
            }
            segments.push(segment);
        }
        for (index, point) in points.iter().enumerate() {
            let next = points.get(index + 1);
            let end = next.map_or(f64::INFINITY, |point| point.beat);
            let slope = if point.curve == TempoCurve::Linear {
                next.map_or(0.0, |next| {
                    (next.bpm - point.bpm) / (next.beat - point.beat)
                })
            } else {
                0.0
            };
            if !slope.is_finite() {
                return Err("Tempo points are too close for a finite ramp".into());
            }
            let segment = Segment {
                start: point.beat,
                end,
                bpm: point.bpm,
                slope,
                seconds,
            };
            if end.is_finite() {
                seconds += segment.elapsed(end - point.beat);
                if !seconds.is_finite() {
                    return Err("Tempo timeline duration is outside the supported range".into());
                }
            }
            segments.push(segment);
        }
        Ok(Self { base_bpm, segments })
    }

    pub fn tempo_at(&self, beat: f64) -> f64 {
        if !beat.is_finite() || beat < 0.0 {
            return self.base_bpm;
        }
        let segment = self.segment_at(beat);
        segment.bpm + segment.slope * (beat - segment.start)
    }

    pub fn seconds_at_beat(&self, beat: f64) -> f64 {
        if !beat.is_finite() {
            return 0.0;
        }
        if beat < 0.0 {
            return beat * (60.0 / self.base_bpm);
        }
        let segment = self.segment_at(beat);
        segment.seconds + segment.elapsed(beat - segment.start)
    }

    pub fn beat_at_seconds(&self, seconds: f64) -> f64 {
        if !seconds.is_finite() {
            return 0.0;
        }
        if seconds < 0.0 {
            return seconds * (self.base_bpm / 60.0);
        }
        let index = self
            .segments
            .partition_point(|segment| segment.seconds <= seconds)
            .saturating_sub(1);
        let segment = self.segments[index];
        let beat = segment.start + segment.beats(seconds - segment.seconds);
        beat.clamp(segment.start, segment.end)
    }

    pub fn seconds_between(&self, start: f64, end: f64) -> f64 {
        self.seconds_at_beat(end) - self.seconds_at_beat(start)
    }

    pub fn advance_beats(&self, start: f64, seconds: f64) -> f64 {
        self.beat_at_seconds(self.seconds_at_beat(start) + seconds)
    }

    pub fn next_tempo_boundary(&self, beat: f64) -> Option<f64> {
        self.segments
            .iter()
            .find(|segment| segment.start > beat)
            .map(|segment| segment.start)
    }

    fn segment_at(&self, beat: f64) -> Segment {
        let index = self
            .segments
            .partition_point(|segment| segment.start <= beat)
            .saturating_sub(1);
        self.segments[index]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn close(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-9, "{a} != {b}");
    }

    #[test]
    fn ramp_integral_and_inverse_are_exact() {
        let timeline = TempoTimeline::new(
            120.0,
            &[
                TempoPoint::new(0.0, 80.0, TempoCurve::Linear),
                TempoPoint::new(16.0, 120.0, TempoCurve::Step),
            ],
        )
        .unwrap();
        close(timeline.seconds_at_beat(16.0), 24.0 * (1.5_f64).ln());
        close(timeline.tempo_at(8.0), 100.0);
        for beat in [0.0, 0.01, 2.0, 8.0, 15.999, 16.0, 24.0] {
            close(
                timeline.beat_at_seconds(timeline.seconds_at_beat(beat)),
                beat,
            );
        }
    }

    #[test]
    fn jumps_and_first_point_do_not_create_implicit_ramps() {
        let timeline = TempoTimeline::new(
            120.0,
            &[
                TempoPoint::new(4.0, 80.0, TempoCurve::Step),
                TempoPoint::new(8.0, 100.0, TempoCurve::Linear),
                TempoPoint::new(12.0, 60.0, TempoCurve::Step),
            ],
        )
        .unwrap();
        close(timeline.tempo_at(3.999), 120.0);
        close(timeline.tempo_at(4.0), 80.0);
        close(timeline.seconds_at_beat(8.0), 5.0);
        close(timeline.tempo_at(10.0), 80.0);
        close(timeline.tempo_at(12.0), 60.0);
        close(timeline.advance_beats(3.0, 3.5), 8.0);
        assert_eq!(timeline.next_tempo_boundary(4.0), Some(8.0));
        for beat in [-4.0, 4.0, 9.0, 12.0, 100.0] {
            close(
                timeline.beat_at_seconds(timeline.seconds_at_beat(beat)),
                beat,
            );
        }
    }

    #[test]
    fn constant_map_retains_legacy_timing() {
        let timeline = TempoTimeline::new(120.0, &[]).unwrap();
        close(timeline.seconds_at_beat(8.0), 4.0);
        close(timeline.beat_at_seconds(4.0), 8.0);
        assert_eq!(timeline.next_tempo_boundary(0.0), None);
    }

    #[test]
    fn invalid_maps_are_rejected() {
        for point in [
            TempoPoint::new(-1.0, 120.0, TempoCurve::Step),
            TempoPoint::new(f64::NAN, 120.0, TempoCurve::Step),
            TempoPoint::new(0.0, 0.0, TempoCurve::Step),
            TempoPoint::new(0.0, f64::INFINITY, TempoCurve::Step),
        ] {
            assert!(TempoTimeline::new(120.0, &[point]).is_err());
        }
        let point = TempoPoint::new(1.0, 120.0, TempoCurve::Step);
        assert!(TempoTimeline::new(120.0, &[point.clone(), point]).is_err());
        assert!(
            TempoTimeline::new(
                120.0,
                &[
                    TempoPoint::new(2.0, 120.0, TempoCurve::Step),
                    TempoPoint::new(1.0, 120.0, TempoCurve::Step)
                ]
            )
            .is_err()
        );
    }
}
