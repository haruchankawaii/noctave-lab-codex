//! Deterministic six-string chord shapes for the inspiration map.
//!
//! Every returned shape covers the complete chord and sounds only its pitch
//! classes. A bounded fret/finger heuristic rejects obvious stretches, but is
//! not a substitute for checking a shape on a real guitar with your own hands.

use crate::chord_map::ChordId;

const STRINGS: usize = 6;
const MAX_FRET: u8 = 12;
const MAX_SPAN: u8 = 4;
const SHAPES: usize = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum GuitarTuning {
    #[default]
    Standard,
    IchikaEthereal,
}

impl GuitarTuning {
    pub const ALL: &'static [Self] = &[Self::Standard, Self::IchikaEthereal];

    pub fn name(self) -> &'static str {
        match self {
            Self::Standard => "Standard · E A D G B E",
            Self::IchikaEthereal => "Ethereal · D A C# F# C# D",
        }
    }

    /// Actual MIDI pitches, from the lowest physical string to the highest.
    pub fn open_notes(self) -> [u8; STRINGS] {
        match self {
            Self::Standard => [40, 45, 50, 55, 59, 64],
            Self::IchikaEthereal => [38, 45, 49, 54, 61, 62],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuitarVoicing {
    /// Low-to-high physical strings; None means mute and Some(0) means open.
    pub frets: [Option<u8>; STRINGS],
    /// One actual MIDI pitch for each sounding string, in physical-string order.
    pub notes: Vec<u8>,
    /// First displayed fret; one for nut/open-position shapes.
    pub first_fret: u8,
    /// Width of the positive frets, inclusive. Open strings do not add a stretch.
    pub fret_span: u8,
    /// Estimated minimum fingers, including feasible same-fret barres.
    pub finger_count: u8,
    pub pitch_class_coverage: usize,
    pub root_position: bool,
}

#[derive(Clone, Copy)]
struct Position {
    fret: Option<u8>,
    pitch_class: u16,
}

#[derive(Clone, Copy)]
struct Candidate {
    frets: [Option<u8>; STRINGS],
    score: i32,
    min_fret: u8,
    max_fret: u8,
    fingers: u8,
    root_position: bool,
}

impl Candidate {
    fn before(&self, other: &Self) -> bool {
        self.score < other.score || (self.score == other.score && self.frets < other.frets)
    }
}

struct Search {
    open: [u8; STRINGS],
    target: u16,
    root: u8,
    positions: [[Position; 8]; STRINGS],
    counts: [usize; STRINGS],
    suffix_masks: [u16; STRINGS + 1],
    best: [Option<Candidate>; SHAPES],
}

impl Search {
    fn new(chord: ChordId, tuning: GuitarTuning) -> Self {
        let root = chord.root % 12;
        let target = chord
            .quality
            .intervals()
            .iter()
            .fold(0, |mask, interval| mask | (1 << ((root + interval) % 12)));
        let mut search = Self {
            open: tuning.open_notes(),
            target,
            root,
            positions: [[Position {
                fret: None,
                pitch_class: 0,
            }; 8]; STRINGS],
            counts: [0; STRINGS],
            suffix_masks: [0; STRINGS + 1],
            best: [None; SHAPES],
        };
        for string in 0..STRINGS {
            for fret in 0..=MAX_FRET {
                let pitch_class = 1 << ((search.open[string] + fret) % 12);
                if target & pitch_class != 0 {
                    let count = search.counts[string];
                    search.positions[string][count] = Position {
                        fret: Some(fret),
                        pitch_class,
                    };
                    search.counts[string] += 1;
                }
            }
            // Muting is always possible, including a low or high edge string.
            search.counts[string] += 1;
        }
        for string in (0..STRINGS).rev() {
            search.suffix_masks[string] = search.suffix_masks[string + 1]
                | search.positions[string][..search.counts[string]]
                    .iter()
                    .fold(0, |mask, position| mask | position.pitch_class);
        }
        search
    }

    fn walk(
        &mut self,
        string: usize,
        frets: &mut [Option<u8>; STRINGS],
        mask: u16,
        sounding: usize,
        min_fret: u8,
        max_fret: u8,
    ) {
        if (mask | self.suffix_masks[string]) != self.target
            || sounding + STRINGS - string < self.target.count_ones() as usize
        {
            return;
        }
        if string == STRINGS {
            if mask != self.target {
                return;
            }
            self.consider(*frets, min_fret, max_fret, sounding);
            return;
        }
        for index in 0..self.counts[string] {
            let position = self.positions[string][index];
            let (next_min, next_max) = match position.fret {
                Some(fret) if fret > 0 => (min_fret.min(fret), max_fret.max(fret)),
                _ => (min_fret, max_fret),
            };
            if next_max > 0 && next_max - next_min >= MAX_SPAN {
                continue;
            }
            frets[string] = position.fret;
            self.walk(
                string + 1,
                frets,
                mask | position.pitch_class,
                sounding + usize::from(position.fret.is_some()),
                next_min,
                next_max,
            );
        }
    }

    fn consider(
        &mut self,
        frets: [Option<u8>; STRINGS],
        min_fret: u8,
        max_fret: u8,
        sounding: usize,
    ) {
        let fingers = estimated_fingers(&frets);
        if fingers > 4 {
            return;
        }
        let first = frets.iter().position(Option::is_some).unwrap();
        let last = frets.iter().rposition(Option::is_some).unwrap();
        let interior_mutes = frets[first..=last]
            .iter()
            .filter(|fret| fret.is_none())
            .count();
        let open_strings = frets.iter().filter(|fret| **fret == Some(0)).count();
        let bass = frets
            .iter()
            .enumerate()
            .filter_map(|(string, fret)| fret.map(|fret| self.open[string] + fret))
            .min()
            .unwrap();
        let root_position = bass % 12 == self.root;
        let min_fret = if max_fret == 0 { 0 } else { min_fret };
        let span = if max_fret == 0 {
            0
        } else {
            max_fret - min_fret + 1
        };
        // Prefer straightforward strumming, low position and ringing strings.
        // Inversions remain valid alternatives instead of being discarded.
        let score = interior_mutes as i32 * 28
            + (STRINGS - sounding) as i32 * 3
            + min_fret as i32 * 4
            + max_fret as i32
            + span as i32 * 2
            + fingers as i32 * 2
            - open_strings as i32 * 3
            - sounding as i32 * 2
            - if root_position { 20 } else { 0 };
        let candidate = Candidate {
            frets,
            score,
            min_fret,
            max_fret,
            fingers,
            root_position,
        };
        for index in 0..SHAPES {
            if self.best[index].is_none_or(|previous| candidate.before(&previous)) {
                for shift in (index + 1..SHAPES).rev() {
                    self.best[shift] = self.best[shift - 1];
                }
                self.best[index] = Some(candidate);
                break;
            }
        }
    }
}

/// Count fingers for each fret, splitting a possible barre whenever a lower
/// fretted or open string must ring inside it. A muted string may be skipped.
fn estimated_fingers(frets: &[Option<u8>; STRINGS]) -> u8 {
    let mut fingers = 0;
    for fret in 1..=MAX_FRET {
        let mut group = false;
        for position in frets {
            match position {
                Some(position) if *position == fret => {
                    if !group {
                        fingers += 1;
                        group = true;
                    }
                }
                Some(position) if *position < fret => group = false,
                _ => {}
            }
        }
    }
    fingers
}

/// Find up to three complete, distinct six-string voicings. Search is bounded
/// to fret 12 and at most four consecutive positive frets, with no wrong notes
/// or omitted extensions. A caller should cache by chord and tuning.
pub fn guitar_voicings(chord: ChordId, tuning: GuitarTuning) -> Vec<GuitarVoicing> {
    let mut search = Search::new(chord, tuning);
    search.walk(0, &mut [None; STRINGS], 0, 0, MAX_FRET + 1, 0);
    search
        .best
        .iter()
        .flatten()
        .map(|candidate| GuitarVoicing {
            frets: candidate.frets,
            notes: candidate
                .frets
                .iter()
                .enumerate()
                .filter_map(|(string, fret)| fret.map(|fret| search.open[string] + fret))
                .collect(),
            first_fret: if candidate.max_fret <= 4 {
                1
            } else {
                candidate.min_fret
            },
            fret_span: if candidate.max_fret == 0 {
                0
            } else {
                candidate.max_fret - candidate.min_fret + 1
            },
            finger_count: candidate.fingers,
            pitch_class_coverage: search.target.count_ones() as usize,
            root_position: candidate.root_position,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chord_map::{GraphOptions, MapStyle, build_graph};
    use crate::harmony::{ChordQuality, TonalMode, degree_root, diatonic_quality};
    use std::collections::{BTreeSet, HashSet};

    fn verify(chord: ChordId, tuning: GuitarTuning, shapes: &[GuitarVoicing]) {
        assert!(
            !shapes.is_empty(),
            "No complete shape for {chord:?} / {tuning:?}"
        );
        assert!(shapes.len() <= 3);
        let target: BTreeSet<_> = chord
            .quality
            .intervals()
            .iter()
            .map(|interval| (chord.root + interval) % 12)
            .collect();
        let open = tuning.open_notes();
        let mut distinct = BTreeSet::new();
        for shape in shapes {
            assert!(distinct.insert(shape.frets));
            let expected: Vec<_> = shape
                .frets
                .iter()
                .enumerate()
                .filter_map(|(string, fret)| fret.map(|fret| open[string] + fret))
                .collect();
            assert_eq!(shape.notes, expected);
            assert_eq!(
                shape
                    .notes
                    .iter()
                    .map(|note| note % 12)
                    .collect::<BTreeSet<_>>(),
                target
            );
            assert_eq!(shape.pitch_class_coverage, target.len());
            assert!(shape.notes.iter().copied().collect::<BTreeSet<_>>().len() >= target.len());
            assert!(shape.frets.iter().flatten().all(|fret| *fret <= MAX_FRET));
            assert!(shape.fret_span <= MAX_SPAN);
            let positive: Vec<_> = shape
                .frets
                .iter()
                .flatten()
                .copied()
                .filter(|fret| *fret > 0)
                .collect();
            if let (Some(minimum), Some(maximum)) = (positive.iter().min(), positive.iter().max()) {
                assert!(maximum - minimum < 4, "Five fret stretch: {shape:?}");
                assert_eq!(shape.fret_span, maximum - minimum + 1);
                assert!((shape.first_fret..shape.first_fret + 4).contains(minimum));
                assert!((shape.first_fret..shape.first_fret + 4).contains(maximum));
            } else {
                assert_eq!(shape.fret_span, 0);
            }
            assert!(shape.finger_count <= 4);
            assert_eq!(
                shape.root_position,
                shape.notes.iter().min().unwrap() % 12 == chord.root % 12
            );
        }
    }

    #[test]
    fn guitar_chord_shapes_cover_every_graph_color_in_both_tunings() {
        let mut verified = HashSet::new();
        for &style in MapStyle::ALL {
            for &mode in TonalMode::ALL {
                for root in 0..12 {
                    let graph = build_graph(GraphOptions {
                        key_root: root,
                        mode,
                        style,
                        ..Default::default()
                    });
                    for node in graph.nodes {
                        for &tuning in GuitarTuning::ALL {
                            if verified.insert((node.id, tuning)) {
                                verify(node.id, tuning, &guitar_voicings(node.id, tuning));
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn all_manual_modes_have_real_complete_diatonic_shapes_in_every_transposition() {
        let mut verified = HashSet::new();
        for &mode in TonalMode::ALL {
            for key in 0..12 {
                let scale: BTreeSet<_> = mode
                    .intervals()
                    .iter()
                    .map(|step| (key + step) % 12)
                    .collect();
                for degree in 0..7 {
                    for seventh in [false, true] {
                        let id = ChordId::new(
                            degree_root(key, mode, degree),
                            diatonic_quality(mode, degree, seventh),
                        );
                        assert!(
                            id.quality
                                .intervals()
                                .iter()
                                .all(|step| scale.contains(&((id.root + step) % 12)))
                        );
                        for &tuning in GuitarTuning::ALL {
                            if verified.insert((id, tuning)) {
                                verify(id, tuning, &guitar_voicings(id, tuning));
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn guitar_standard_candidates_include_familiar_c_and_a_minor() {
        let c = guitar_voicings(ChordId::new(0, ChordQuality::Major), GuitarTuning::Standard);
        assert!(
            c.iter()
                .any(|shape| shape.frets == [None, Some(3), Some(2), Some(0), Some(1), Some(0)]),
            "{c:?}"
        );
        let am = guitar_voicings(ChordId::new(9, ChordQuality::Minor), GuitarTuning::Standard);
        assert!(
            am.iter()
                .any(|shape| shape.frets == [None, Some(0), Some(2), Some(2), Some(1), Some(0)]),
            "{am:?}"
        );
    }

    #[test]
    fn guitar_ethereal_open_strings_are_a_complete_d_major_seven() {
        let chord = ChordId::new(2, ChordQuality::Major7);
        let shapes = guitar_voicings(chord, GuitarTuning::IchikaEthereal);
        verify(chord, GuitarTuning::IchikaEthereal, &shapes);
        assert_eq!(shapes[0].frets, [Some(0); 6]);
        assert_eq!(shapes[0].notes, [38, 45, 49, 54, 61, 62]);
        assert_eq!(shapes[0].finger_count, 0);
        assert_eq!(shapes[0].fret_span, 0);
    }

    #[test]
    fn guitar_finger_heuristic_does_not_barre_across_required_open_or_lower_strings() {
        assert_eq!(
            estimated_fingers(&[Some(1), Some(0), Some(1), Some(0), Some(1), Some(0)]),
            3
        );
        assert_eq!(
            estimated_fingers(&[Some(2), Some(4), Some(4), Some(3), Some(2), Some(2)]),
            3
        );
        assert_eq!(
            estimated_fingers(&[Some(5), Some(2), Some(5), Some(3), Some(5), Some(4)]),
            6
        );
    }

    #[test]
    fn guitar_solver_is_deterministic_for_all_quality_roots_and_bounds_search() {
        for quality in [
            ChordQuality::Major,
            ChordQuality::Minor,
            ChordQuality::Diminished,
            ChordQuality::Dominant7,
            ChordQuality::Major7,
            ChordQuality::Minor7,
            ChordQuality::Sus2,
            ChordQuality::Sus4,
            ChordQuality::Power,
            ChordQuality::Add9,
            ChordQuality::Major9,
            ChordQuality::Minor9,
            ChordQuality::Diminished7,
            ChordQuality::HalfDiminished7,
            ChordQuality::Sixth,
            ChordQuality::Minor6,
            ChordQuality::Augmented,
        ] {
            for root in 0..12 {
                let chord = ChordId::new(root, quality);
                for &tuning in GuitarTuning::ALL {
                    let shapes = guitar_voicings(chord, tuning);
                    verify(chord, tuning, &shapes);
                    assert_eq!(shapes, guitar_voicings(chord, tuning));
                }
            }
        }
    }
}
