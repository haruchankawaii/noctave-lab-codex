use crate::model::{Clip, ClipContent};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MidiControl {
    PitchBend(u16),
    Modulation(u8),
    Sustain(u8),
}

impl MidiControl {
    pub const COUNT: usize = 3;
    pub const NEUTRAL: [Self; Self::COUNT] = [Self::PitchBend(8192), Self::Modulation(0), Self::Sustain(0)];

    pub fn index(self) -> usize {
        match self {
            Self::PitchBend(_) => 0,
            Self::Modulation(_) => 1,
            Self::Sustain(_) => 2,
        }
    }

    pub fn is_valid(self) -> bool {
        match self {
            Self::PitchBend(value) => value <= 16383,
            Self::Modulation(value) | Self::Sustain(value) => value <= 127,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct MidiControlPoint {
    pub beat: f64,
    pub control: MidiControl,
}

/// Controller time follows a clip's source offset, just like note time.
/// Restore a held value at the start of a trim or a split.
pub(crate) fn window(
    points: &[MidiControlPoint],
    start: f64,
    end: f64,
) -> Vec<MidiControlPoint> {
    let mut prior = [None::<MidiControlPoint>; MidiControl::COUNT];
    let mut inside = Vec::new();
    for &point in points {
        if point.beat < start {
            let entry = &mut prior[point.control.index()];
            if entry.is_none_or(|previous| previous.beat <= point.beat) {
                *entry = Some(point);
            }
        } else if point.beat < end {
            inside.push(MidiControlPoint { beat: point.beat - start, ..point });
        }
    }
    let mut clipped: Vec<_> = prior.into_iter().flatten()
        .map(|point| MidiControlPoint { beat: 0.0, ..point }).collect();
    clipped.extend(inside);
    clipped.sort_by(|a, b| a.beat.total_cmp(&b.beat));
    clipped
}

/// Controllers act on the instrument channel. If expressive clips
/// overlap, the last controller event wins until its source clip ends.
pub(crate) fn schedule<'a>(clips: impl IntoIterator<Item = &'a Clip>) -> Vec<MidiControlPoint> {
    let mut edges = Vec::new();
    for (index, clip) in clips.into_iter().enumerate() {
        if clip.midi_controls.is_empty() || !matches!(clip.content, ClipContent::Midi { .. }) {
            continue;
        }
        let points = window(
            &clip.midi_controls,
            clip.source_offset_beats,
            clip.source_offset_beats + clip.length_beats,
        );
        if points.is_empty() {
            continue;
        }
        edges.extend(points.into_iter().map(|point| {
            (clip.start_beat + point.beat, index, Some(point.control))
        }));
        edges.push((clip.end_beat(), index, None));
    }
    edges.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.2.is_some().cmp(&b.2.is_some())));

    let mut active: [BTreeMap<usize, (usize, MidiControl)>; MidiControl::COUNT] = Default::default();
    let mut current = MidiControl::NEUTRAL;
    let mut schedule = Vec::new();
    let mut order = 0;
    for group in edges.chunk_by(|a, b| a.0 == b.0) {
        for &(_, clip, control) in group {
            if let Some(control) = control {
                active[control.index()].insert(clip, (order, control));
                order += 1;
            } else {
                for values in &mut active {
                    values.remove(&clip);
                }
            }
        }
        for (i, last) in current.iter_mut().enumerate() {
            let value = active[i].values().max_by_key(|(index, _)| *index)
                .map_or(MidiControl::NEUTRAL[i], |&(_, value)| value);
            if *last != value {
                *last = value;
                schedule.push(MidiControlPoint { beat: group[0].0, control: value });
            }
        }
    }
    schedule
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trimmed_control_is_chased_and_overlapping_clip_restores_previous_value() {
        let mut a = Clip::midi("Bend", 1.0, 4.0, Vec::new());
        a.source_offset_beats = 2.0;
        a.midi_controls = vec![
            MidiControlPoint { beat: 1.0, control: MidiControl::PitchBend(10000) },
            MidiControlPoint { beat: 4.0, control: MidiControl::Modulation(73) },
        ];
        let mut b = Clip::midi("Overlap", 2.0, 2.0, Vec::new());
        b.midi_controls = vec![MidiControlPoint { beat: 0.0, control: MidiControl::PitchBend(6000) }];
        assert_eq!(schedule([&a, &b]), [
            MidiControlPoint { beat: 1.0, control: MidiControl::PitchBend(10000) },
            MidiControlPoint { beat: 2.0, control: MidiControl::PitchBend(6000) },
            MidiControlPoint { beat: 3.0, control: MidiControl::Modulation(73) },
            MidiControlPoint { beat: 4.0, control: MidiControl::PitchBend(10000) },
            MidiControlPoint { beat: 5.0, control: MidiControl::PitchBend(8192) },
            MidiControlPoint { beat: 5.0, control: MidiControl::Modulation(0) },
        ]);
    }
}
