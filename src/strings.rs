//! Source-backed Noctave string layouts and non-destructive MIDI fingerings.
//!
//! A string position is editor metadata, never a fabricated MIDI keyswitch.
//! The installed Noctave Guitar accepts sounding MIDI pitches and chooses its
//! own voice/string in Auto mode. Persisted editor positions retain the user's
//! intent without replacing pitches, changing velocity, or losing imported notes.
use crate::model::Note;
use serde::{Deserialize, Serialize};

pub const NOCTAVE_BASS_CLASS: &str = "4E6F6374617665426173735630303031";
pub const NOCTAVE_GUITAR_CLASS: &str = "4E6F6374617665477569746172563031";
pub const SAMPLED_BASS_CLASS: &str = "EA5D72B3CB694F918A6ECF3BA5D70846";
pub const SAMPLED_GUITAR_CLASS: &str = "63E45953926F43349D24161AD07EBBB9";
pub const MAX_STRINGS: usize = 16;
pub const MAX_FRET: u8 = 48;
/// The string-roll detail editor presents two octaves, including the open string.
pub const STRING_ROLL_MAX_FRET: u8 = 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StringPosition {
    /// Zero is the lowest physical string. Display ordering may be reversed.
    pub string: u8,
    pub fret: u8,
}

impl StringPosition {
    pub fn validate(self) -> Result<(), String> {
        if usize::from(self.string) >= MAX_STRINGS || self.fret > MAX_FRET {
            return Err("String position is outside the supported string/fret range".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StringLayout {
    /// Sounding open-string MIDI pitches, ordered from lowest physical string.
    pub tuning: Vec<u8>,
    pub max_fret: u8,
}

impl StringLayout {
    pub fn validate(&self) -> Result<(), String> {
        if self.tuning.is_empty() || self.tuning.len() > MAX_STRINGS {
            return Err("Choose between 1 and 16 strings".into());
        }
        if self.max_fret > MAX_FRET || self.tuning.iter().any(|pitch| *pitch > 127) {
            return Err("String tuning or fret range is outside MIDI bounds".into());
        }
        Ok(())
    }

    /// Highest fret on this string that is inside both the instrument and MIDI
    /// ranges. A high custom tuning must not overflow when the editor is opened.
    pub fn max_playable_fret(&self, string: u8) -> Option<u8> {
        let open = *self.tuning.get(usize::from(string))?;
        Some(self.max_fret.min(127_u8.checked_sub(open)?))
    }

    pub fn pitch(&self, position: StringPosition) -> Option<u8> {
        if position.fret > self.max_fret {
            return None;
        }
        self.tuning
            .get(usize::from(position.string))?
            .checked_add(position.fret)
            .filter(|pitch| *pitch <= 127)
    }

    pub fn positions_for_pitch(&self, pitch: u8) -> Vec<StringPosition> {
        let mut positions: Vec<_> = self
            .tuning
            .iter()
            .enumerate()
            .filter_map(|(string, open)| {
                let fret = pitch.checked_sub(*open)?;
                (fret <= self.max_fret).then_some(StringPosition {
                    string: string as u8,
                    fret,
                })
            })
            .collect();
        positions.sort_by_key(|position| (position.fret, std::cmp::Reverse(position.string)));
        positions
    }

    /// Resolve a playable fingering for imported MIDI without writing it back.
    /// Explicit valid choices are retained. Simultaneous unassigned notes use a
    /// bounded matching pass so a low-cost first choice does not strand another
    /// chord tone. Notes outside the tuning, or beyond physical polyphony, remain
    /// unassigned and audible in the unchanged MIDI sequence.
    pub fn resolved_positions(&self, notes: &[Note]) -> Vec<Option<StringPosition>> {
        let mut result = vec![None; notes.len()];
        if self.validate().is_err() {
            return result;
        }
        for (index, note) in notes.iter().enumerate() {
            result[index] = note
                .string_position
                .filter(|position| self.pitch(*position) == Some(note.pitch));
        }
        let reserved: Vec<_> = (0..self.tuning.len())
            .map(|string| {
                ReservedIntervals::new(notes.iter().zip(&result).filter_map(|(note, position)| {
                    position
                        .is_some_and(|position| usize::from(position.string) == string)
                        .then_some((note.start_beat, note.start_beat + note.length_beats))
                }))
            })
            .collect();
        let mut active_until = vec![f64::NEG_INFINITY; self.tuning.len()];
        let mut order: Vec<_> = (0..notes.len())
            .filter(|index| result[*index].is_none())
            .collect();
        order.sort_by(|a, b| {
            notes[*a]
                .start_beat
                .total_cmp(&notes[*b].start_beat)
                .then_with(|| notes[*a].pitch.cmp(&notes[*b].pitch))
                .then_with(|| a.cmp(b))
        });
        let mut next = 0;
        while next < order.len() {
            let start = notes[order[next]].start_beat;
            let end = order[next..]
                .iter()
                .position(|index| (notes[*index].start_beat - start).abs() > 1e-7)
                .map_or(order.len(), |offset| next + offset);
            let group = &order[next..end];
            let candidates: Vec<Vec<StringPosition>> = group
                .iter()
                .map(|index| {
                    self.positions_for_pitch(notes[*index].pitch)
                        .into_iter()
                        .filter(|candidate| {
                            let string = usize::from(candidate.string);
                            let note = &notes[*index];
                            active_until[string] <= note.start_beat + 1e-9
                                && !reserved[string].overlaps(note)
                        })
                        .collect()
                })
                .collect();
            let mut owners = vec![None; self.tuning.len()];
            let mut matched = vec![None; group.len()];
            let mut constrained: Vec<_> = (0..group.len()).collect();
            constrained.sort_by_key(|index| (candidates[*index].len(), notes[group[*index]].pitch));
            for index in constrained {
                let mut visited = vec![false; self.tuning.len()];
                match_string(index, &candidates, &mut owners, &mut matched, &mut visited);
            }
            for (index, position) in group.iter().zip(matched) {
                result[*index] = position;
                if let Some(position) = position {
                    let string = usize::from(position.string);
                    active_until[string] = active_until[string]
                        .max(notes[*index].start_beat + notes[*index].length_beats);
                }
            }
            next = end;
        }
        result
    }
}

struct ReservedIntervals {
    starts: Vec<f64>,
    max_ends: Vec<f64>,
}

impl ReservedIntervals {
    fn new(intervals: impl Iterator<Item = (f64, f64)>) -> Self {
        let mut intervals: Vec<_> = intervals.collect();
        intervals.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut result = Self {
            starts: Vec::new(),
            max_ends: Vec::new(),
        };
        let mut max_end = f64::NEG_INFINITY;
        for (start, end) in intervals {
            max_end = max_end.max(end);
            result.starts.push(start);
            result.max_ends.push(max_end);
        }
        result
    }

    fn overlaps(&self, note: &Note) -> bool {
        let end = note.start_beat + note.length_beats;
        let count = self.starts.partition_point(|start| *start < end - 1e-9);
        count > 0 && self.max_ends[count - 1] > note.start_beat + 1e-9
    }
}

fn match_string(
    note: usize,
    candidates: &[Vec<StringPosition>],
    owners: &mut [Option<usize>],
    matched: &mut [Option<StringPosition>],
    visited: &mut [bool],
) -> bool {
    for candidate in &candidates[note] {
        let string = usize::from(candidate.string);
        if visited[string] {
            continue;
        }
        visited[string] = true;
        if owners[string]
            .is_none_or(|owner| match_string(owner, candidates, owners, matched, visited))
        {
            owners[string] = Some(note);
            matched[note] = Some(*candidate);
            return true;
        }
    }
    false
}

pub fn is_noctave(class_id: &str) -> bool {
    class_id.eq_ignore_ascii_case(NOCTAVE_BASS_CLASS)
        || class_id.eq_ignore_ascii_case(NOCTAVE_GUITAR_CLASS)
}

/// Verified Noctave core config.rs and persisted Session defaults, including the
/// installed Bass v0.1.2 bass-session-v1 snapshot. Both use frets 0 through 24.
pub fn noctave_default_layout(class_id: &str) -> Option<StringLayout> {
    if class_id.eq_ignore_ascii_case(NOCTAVE_GUITAR_CLASS) {
        Some(StringLayout {
            tuning: vec![31, 38, 43, 48, 53, 57, 62],
            max_fret: 24,
        })
    } else if class_id.eq_ignore_ascii_case(NOCTAVE_BASS_CLASS) {
        Some(StringLayout {
            tuning: vec![23, 28, 33, 38, 43],
            max_fret: 24,
        })
    } else {
        None
    }
}

/// Read the instrument's persisted performance tuning from a captured NIH-plug
/// state. Accepts the current vst3-host component/controller envelope and legacy
/// raw component JSON. Other vendors, future versions and malformed states are
/// left opaque. The original state is never modified.
pub fn noctave_layout_from_state(class_id: &str, state: &[u8]) -> Option<StringLayout> {
    if !is_noctave(class_id) || state.len() > 64 * 1024 * 1024 {
        return None;
    }
    let component = if state.starts_with(b"VST3HOST_STATE\0\0") {
        if state.len() < 28 || u32::from_le_bytes(state[16..20].try_into().ok()?) != 1 {
            return None;
        }
        let length = u32::from_le_bytes(state[20..24].try_into().ok()?) as usize;
        let controller = u32::from_le_bytes(state[24..28].try_into().ok()?);
        let controller = if controller == u32::MAX {
            0
        } else {
            controller as usize
        };
        let expected = 28_usize.checked_add(length)?.checked_add(controller)?;
        if expected != state.len() {
            return None;
        }
        state.get(28..28 + length)?
    } else {
        state
    };
    let object: serde_json::Value = serde_json::from_slice(component).ok()?;
    let field = if class_id.eq_ignore_ascii_case(NOCTAVE_BASS_CLASS) {
        "bass-session-v1"
    } else {
        "performance-v1"
    };
    let session = object.get("fields")?.get(field)?.as_str()?;
    let session: serde_json::Value = serde_json::from_str(session).ok()?;
    if session.get("version")?.as_u64()? != 1 {
        return None;
    }
    let tuning = session
        .get("tuning")?
        .as_array()?
        .iter()
        .map(|pitch| u8::try_from(pitch.as_u64()?).ok())
        .collect::<Option<Vec<_>>>()?;
    let layout = StringLayout {
        tuning,
        max_fret: 24,
    };
    layout.validate().ok()?;
    if class_id.eq_ignore_ascii_case(NOCTAVE_GUITAR_CLASS) && layout.tuning.len() != 7 {
        return None;
    }
    if class_id.eq_ignore_ascii_case(NOCTAVE_BASS_CLASS) && layout.tuning.len() != 5 {
        return None;
    }
    Some(layout)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(pitch: u8, start_beat: f64, length_beats: f64) -> Note {
        Note {
            pitch,
            start_beat,
            length_beats,
            velocity: 0.6,
            string_position: None,
        }
    }

    #[test]
    fn pitch_and_fret_bounds_never_wrap_midi() {
        let layout = StringLayout {
            tuning: vec![40, 45, 50, 55, 59, 64],
            max_fret: 24,
        };
        assert_eq!(
            layout.pitch(StringPosition {
                string: 0,
                fret: 24
            }),
            Some(64)
        );
        assert_eq!(layout.pitch(StringPosition { string: 6, fret: 0 }), None);
        assert_eq!(
            layout.pitch(StringPosition {
                string: 0,
                fret: 25
            }),
            None
        );
        let high = StringLayout {
            tuning: vec![127],
            max_fret: 24,
        };
        assert_eq!(high.pitch(StringPosition { string: 0, fret: 1 }), None);
        assert!(
            StringLayout {
                tuning: vec![],
                max_fret: 24
            }
            .validate()
            .is_err()
        );
        assert!(
            StringLayout {
                tuning: vec![40; 17],
                max_fret: 24
            }
            .validate()
            .is_err()
        );
    }

    #[test]
    fn playable_fret_limit_respects_each_strings_actual_tuning() {
        let layout = StringLayout {
            tuning: vec![28, 120, 127],
            max_fret: 24,
        };
        assert_eq!(layout.max_playable_fret(0), Some(24));
        assert_eq!(layout.max_playable_fret(1), Some(7));
        assert_eq!(layout.max_playable_fret(2), Some(0));
        assert_eq!(layout.max_playable_fret(3), None);
        let invalid = StringLayout {
            tuning: vec![128],
            max_fret: 24,
        };
        assert_eq!(invalid.max_playable_fret(0), None);
    }

    #[test]
    fn ambiguous_pitch_keeps_the_authored_string() {
        let layout = StringLayout {
            tuning: vec![40, 45, 50, 55, 59, 64],
            max_fret: 24,
        };
        let mut authored = note(64, 0.0, 1.0);
        authored.string_position = Some(StringPosition {
            string: 0,
            fret: 24,
        });
        assert_eq!(
            layout.resolved_positions(&[authored]),
            vec![Some(StringPosition {
                string: 0,
                fret: 24
            })]
        );
    }

    #[test]
    fn chord_matching_does_not_strand_a_constrained_pitch() {
        let layout = StringLayout {
            tuning: vec![40, 45],
            max_fret: 5,
        };
        let notes = vec![note(45, 0.0, 1.0), note(40, 0.0, 1.0)];
        let before = notes.clone();
        let resolved = layout.resolved_positions(&notes);
        assert_eq!(resolved[0], Some(StringPosition { string: 1, fret: 0 }));
        assert_eq!(resolved[1], Some(StringPosition { string: 0, fret: 0 }));
        assert_eq!(notes, before);
    }

    #[test]
    fn imported_notes_respect_held_strings_and_keep_unplayable_notes() {
        let layout = StringLayout {
            tuning: vec![40, 45],
            max_fret: 5,
        };
        let notes = vec![
            note(40, 0.0, 4.0),
            note(45, 1.0, 1.0),
            note(44, 2.0, 1.0),
            note(99, 0.0, 1.0),
        ];
        let result = layout.resolved_positions(&notes);
        assert_eq!(result[0].unwrap().string, 0);
        assert_eq!(result[1].unwrap().string, 1);
        assert_eq!(result[2], None);
        assert_eq!(result[3], None);
        assert_eq!(notes[3].pitch, 99);
    }

    #[test]
    fn same_string_can_be_reused_at_the_exact_note_end() {
        let layout = StringLayout {
            tuning: vec![40],
            max_fret: 24,
        };
        let result = layout.resolved_positions(&[note(40, 0.0, 1.0), note(45, 1.0, 1.0)]);
        assert!(result.iter().all(Option::is_some));
    }

    #[test]
    fn legacy_note_json_does_not_gain_a_fake_fingering() {
        let note: Note =
            serde_json::from_str(r#"{"pitch":64,"start_beat":0,"length_beats":1,"velocity":0.7}"#)
                .unwrap();
        assert_eq!(note.string_position, None);
        assert!(
            !serde_json::to_string(&note)
                .unwrap()
                .contains("string_position")
        );
    }

    #[test]
    fn captured_performance_tuning_and_envelope_are_read_without_modification() {
        let state = serde_json::to_vec(&serde_json::json!({"version":"0.1.4","params":{},"fields":{"performance-v1":serde_json::json!({"version":1,"tuning":[28,35,40,45,50,54,59]}).to_string()}})).unwrap();
        let layout = noctave_layout_from_state(NOCTAVE_GUITAR_CLASS, &state).unwrap();
        assert_eq!(layout.tuning, vec![28, 35, 40, 45, 50, 54, 59]);
        let mut envelope = b"VST3HOST_STATE\0\0".to_vec();
        envelope.extend_from_slice(&1_u32.to_le_bytes());
        envelope.extend_from_slice(&(state.len() as u32).to_le_bytes());
        envelope.extend_from_slice(&u32::MAX.to_le_bytes());
        envelope.extend_from_slice(&state);
        assert_eq!(
            noctave_layout_from_state(NOCTAVE_GUITAR_CLASS, &envelope),
            Some(layout)
        );
        assert_eq!(
            noctave_layout_from_state("00000000000000000000000000000000", &envelope),
            None
        );
        envelope.push(0);
        assert_eq!(
            noctave_layout_from_state(NOCTAVE_GUITAR_CLASS, &envelope),
            None
        );
    }

    #[test]
    fn bass_uses_its_own_session_field_and_rejects_an_unverified_string_count() {
        let captured = |tuning: Vec<u8>| {
            serde_json::to_vec(&serde_json::json!({
                "version":"0.1.2", "params":{}, "fields":{
                    "bass-session-v1":serde_json::json!({"version":1,"tuning":tuning}).to_string()
                }
            }))
            .unwrap()
        };
        assert_eq!(
            noctave_layout_from_state(NOCTAVE_BASS_CLASS, &captured(vec![23, 28, 33, 38, 43])),
            noctave_default_layout(NOCTAVE_BASS_CLASS)
        );
        assert!(
            noctave_layout_from_state(NOCTAVE_BASS_CLASS, &captured(vec![28, 33, 38, 43]))
                .is_none()
        );
        assert!(
            noctave_layout_from_state(NOCTAVE_GUITAR_CLASS, &captured(vec![23, 28, 33, 38, 43]))
                .is_none()
        );
    }
}
