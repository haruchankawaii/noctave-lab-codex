//! Song intent and non-destructive, source-linked section variations.
use crate::harmony::{HarmonyMode, HarmonyMood};
use crate::model::{Clip, ClipContent, HarmonyEvent, Project, SongSection, TrackKind};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

const EPS: f64 = 1e-7;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SectionEnding {
    #[default]
    Soft,
    Open,
    Strong,
}
impl SectionEnding {
    pub const ALL: &[Self] = &[Self::Soft, Self::Open, Self::Strong];
    pub fn name(self) -> &'static str {
        match self {
            Self::Soft => "Soft ending",
            Self::Open => "Open ending",
            Self::Strong => "Strong ending",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SectionVariation {
    #[default]
    Exact,
    Small,
    Moderate,
    Reharmonize,
    NewFunction,
}
impl SectionVariation {
    pub const ALL: &[Self] = &[
        Self::Exact,
        Self::Small,
        Self::Moderate,
        Self::Reharmonize,
        Self::NewFunction,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Exact => "Exact copy",
            Self::Small => "Small variation",
            Self::Moderate => "Moderate variation",
            Self::Reharmonize => "Reharmonize",
            Self::NewFunction => "New harmonic function",
        }
    }
    pub fn generates_harmony(self) -> bool {
        matches!(self, Self::Reharmonize | Self::NewFunction)
    }
}

/// Intent is persisted separately from audio/MIDI. Editing a curve never rewrites music.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SectionDesign {
    pub energy: f32,
    pub tension: f32,
    pub complexity: f32,
    pub harmonic_familiarity: f32,
    pub bass_activity: f32,
    pub drum_activity: f32,
    pub ending: SectionEnding,
    pub parent: Option<Uuid>,
    pub variation: SectionVariation,
    pub seed: u64,
}
impl Default for SectionDesign {
    fn default() -> Self {
        Self {
            energy: 0.5,
            tension: 0.4,
            complexity: 0.5,
            harmonic_familiarity: 0.7,
            bass_activity: 0.5,
            drum_activity: 0.5,
            ending: SectionEnding::Soft,
            parent: None,
            variation: SectionVariation::Exact,
            seed: 812934,
        }
    }
}
impl SectionDesign {
    pub fn validate(&self) -> Result<(), String> {
        for (label, value) in [
            ("Energy", self.energy),
            ("Tension", self.tension),
            ("Complexity", self.complexity),
            ("Harmonic familiarity", self.harmonic_familiarity),
            ("Bass activity", self.bass_activity),
            ("Drum activity", self.drum_activity),
        ] {
            if !value.is_finite() || !(0.0..=1.0).contains(&value) {
                return Err(format!("Section {label} must be between 0 and 1"));
            }
        }
        Ok(())
    }
}

/// Validate references and cycles iteratively, including very long parent chains.
pub fn validate_sections(sections: &[SongSection]) -> Result<(), String> {
    let mut parents = HashMap::with_capacity(sections.len());
    for section in sections {
        if section.name.trim().is_empty() {
            return Err("Song section needs a name".into());
        }
        if !section.start_beat.is_finite()
            || section.start_beat < 0.0
            || !section.length_beats.is_finite()
            || section.length_beats <= 0.0
            || !(section.start_beat + section.length_beats).is_finite()
            || section.start_beat + section.length_beats <= section.start_beat
        {
            return Err("Song section needs a finite positive beat range".into());
        }
        section.design.validate()?;
        if parents.insert(section.id, section.design.parent).is_some() {
            return Err("Duplicate song section identifier".into());
        }
    }
    for parent in parents.values().flatten() {
        if !parents.contains_key(parent) {
            return Err("Section parent no longer exists".into());
        }
    }
    let mut complete = HashSet::with_capacity(sections.len());
    for section in sections {
        let mut path = HashSet::new();
        let mut current = Some(section.id);
        while let Some(id) = current {
            if complete.contains(&id) {
                break;
            }
            if !path.insert(id) {
                return Err("Section parents must not contain a cycle".into());
            }
            current = parents[&id];
        }
        complete.extend(path);
    }
    Ok(())
}

fn overlaps(start: f64, end: f64, other_start: f64, other_end: f64) -> bool {
    start < other_end - EPS && end > other_start + EPS
}

fn source_is_protected(project: &Project, clip: &Clip) -> bool {
    let mut visited = HashSet::new();
    let mut source = clip.source_clip;
    while let Some(id) = source {
        if !visited.insert(id) {
            break;
        }
        if project.raw_idea(id).is_some_and(|idea| {
            idea.settings.locked
                || idea.settings.lock_rhythm
                || !idea.settings.locked_notes.is_empty()
                || !idea.settings.locked_phrases.is_empty()
        }) {
            return true;
        }
        let Some(original) = project.find_clip(id) else {
            break;
        };
        if original.locked {
            return true;
        }
        source = original.source_clip;
    }
    false
}

fn random(seed: u64, track: usize, clip: usize, note: usize) -> f32 {
    let mut value = seed
        ^ (track as u64).wrapping_mul(0x9e3779b97f4a7c15)
        ^ (clip as u64).wrapping_mul(0xbf58476d1ce4e5b9)
        ^ (note as u64).wrapping_mul(0x94d049bb133111eb);
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
    ((value ^ (value >> 31)) >> 40) as f32 / 16_777_216.0
}

fn vary_clip(
    clip: &mut Clip,
    variation: SectionVariation,
    design: &SectionDesign,
    source_start: f64,
    locks: &[HarmonyEvent],
    track: usize,
    index: usize,
) {
    if clip.locked
        || !matches!(
            variation,
            SectionVariation::Small | SectionVariation::Moderate
        )
    {
        return;
    }
    let mut notes = clip.effective_notes();
    if !matches!(clip.content, ClipContent::Midi { .. }) {
        return;
    }
    for (note_index, note) in notes.iter_mut().enumerate() {
        let start = source_start + note.start_beat;
        if note.velocity == 0.0
            || locks.iter().any(|event| {
                event.locked
                    && overlaps(
                        start,
                        start + note.length_beats,
                        event.start_beat,
                        event.start_beat + event.length_beats,
                    )
            })
        {
            continue;
        }
        let draw = random(design.seed, track, index, note_index) * 2.0 - 1.0;
        let depth = if variation == SectionVariation::Small {
            0.035
        } else {
            0.08
        };
        note.velocity =
            (note.velocity + draw * depth + (design.energy - 0.5) * depth).clamp(0.001, 1.0);
        // Articulation changes retain attacks, pitch and melodic/harmonic function.
        if variation == SectionVariation::Moderate {
            note.length_beats *=
                1.0 - (0.02 + f64::from(draw.abs()) * 0.06) * f64::from(design.complexity);
        }
    }
    clip.source_offset_beats = 0.0;
    clip.content = ClipContent::Midi { notes };
}

/// Copy only the source span. Original clips retain their entire source material.
/// WAV offsets remain measured at base BPM, even under a tempo map.
pub fn duplicate_section(
    project: &Project,
    source_id: Uuid,
    start_beat: f64,
    variation: SectionVariation,
) -> Result<(Project, Uuid), String> {
    project.validate()?;
    let source = project
        .sections
        .iter()
        .find(|section| section.id == source_id)
        .ok_or("Song section no longer exists")?;
    let end_beat = start_beat + source.length_beats;
    if !start_beat.is_finite()
        || start_beat < 0.0
        || !end_beat.is_finite()
        || end_beat <= start_beat
    {
        return Err("Copy destination needs a finite nonnegative start beat".into());
    }
    if project.sections.iter().any(|section| {
        overlaps(
            start_beat,
            end_beat,
            section.start_beat,
            section.start_beat + section.length_beats,
        )
    }) {
        return Err("Choose a destination outside existing song sections".into());
    }
    let source_end = source.start_beat + source.length_beats;
    let mut next = project.clone();
    let mut section = source.clone();
    section.id = Uuid::new_v4();
    section.name = format!("{} · {}", source.name, variation.name());
    section.start_beat = start_beat;
    section.locked = false;
    section.design.parent = Some(source.id);
    section.design.variation = variation;
    let id = section.id;
    next.sections.push(section.clone());
    let mut evidence = Vec::new();
    for (track_index, original) in project.tracks.iter().enumerate() {
        for (clip_index, clip) in original.clips.iter().enumerate() {
            let from = clip.start_beat.max(source.start_beat);
            let to = clip.end_beat().min(source_end);
            if to <= from + EPS {
                continue;
            }
            let protected_source = source_is_protected(project, clip);
            // Explicit reharmonization replaces copied, unlocked harmony parts only.
            if variation.generates_harmony()
                && !clip.locked
                && !protected_source
                && original
                    .role
                    .as_deref()
                    .is_some_and(|role| role.eq_ignore_ascii_case("harmony"))
            {
                continue;
            }
            let mut copy = clip.clone();
            copy.id = Uuid::new_v4();
            copy.source_clip = Some(clip.id);
            copy.start_beat = start_beat + from - source.start_beat;
            if matches!(copy.content, ClipContent::Audio { .. }) {
                copy.source_offset_beats +=
                    project.seconds_between(clip.start_beat, from) * project.bpm / 60.0;
                copy.length_beats = project
                    .advance_beats(copy.start_beat, project.seconds_between(from, to))
                    - copy.start_beat;
            } else {
                copy.length_beats = to - from;
                copy.source_offset_beats += from - clip.start_beat;
            }
            if !protected_source {
                vary_clip(
                    &mut copy,
                    variation,
                    &section.design,
                    from,
                    &project.harmony,
                    track_index,
                    clip_index,
                );
            }
            if original.kind == TrackKind::Midi {
                evidence.push(copy.id);
            }
            if original.kind == TrackKind::Idea
                && let Some(idea) = project.raw_idea(clip.id)
            {
                let mut intent = idea.clone();
                intent.source = copy.id;
                intent.settings.section = Some(id);
                // The original signature deliberately marks moved/trimmed evidence stale.
                next.raw_ideas.push(intent);
            }
            next.tracks[track_index].clips.push(copy);
            next.tracks[track_index].render_cache = None;
        }
    }
    for event in &project.harmony {
        let from = event.start_beat.max(source.start_beat);
        let to = (event.start_beat + event.length_beats).min(source_end);
        if to <= from + EPS {
            continue;
        }
        let mut copy = event.clone();
        copy.id = Uuid::new_v4();
        copy.start_beat = start_beat + from - source.start_beat;
        copy.length_beats = to - from;
        next.harmony.push(copy);
    }
    for track in &mut next.tracks {
        if let Some(original) = project.tracks.iter().find(|t| t.id == track.id) {
            let locked_by_clips =
                !original.clips.is_empty() && original.clips.iter().all(|clip| clip.locked);
            if !locked_by_clips {
                crate::automation::duplicate_section_lanes(
                    &mut track.automation,
                    source.start_beat,
                    source.length_beats,
                    start_beat,
                    Some(id),
                );
            }
        }
    }
    for bus in &mut next.routing.buses {
        crate::automation::duplicate_section_lanes(
            &mut bus.automation,
            source.start_beat,
            source.length_beats,
            start_beat,
            Some(id),
        );
    }
    crate::automation::duplicate_section_lanes(
        &mut next.master_automation,
        source.start_beat,
        source.length_beats,
        start_beat,
        Some(id),
    );
    next.sections
        .sort_by(|a, b| a.start_beat.total_cmp(&b.start_beat));
    next.harmony
        .sort_by(|a, b| a.start_beat.total_cmp(&b.start_beat));
    if variation.generates_harmony() {
        if evidence.len() > 256 {
            return Err("This section has more than 256 MIDI references; reduce its range before generating harmony".into());
        }
        let mut settings = project.harmony_generation.clone();
        settings.mode = HarmonyMode::Generate;
        settings.section = Some(id);
        settings.start_beat = start_beat;
        settings.length_beats = section.length_beats;
        settings.source_ids = evidence;
        settings.complexity = section.design.complexity;
        settings.creativity = (1.0 - section.design.harmonic_familiarity).max(
            if variation == SectionVariation::NewFunction {
                0.7
            } else {
                0.25
            },
        );
        settings.mood = if section.design.tension > 0.65 {
            HarmonyMood::Dark
        } else if section.design.energy > 0.65 {
            HarmonyMood::Bright
        } else {
            HarmonyMood::Neutral
        };
        settings.seed = section.design.seed;
        settings.include_parts = false;
        // Keep ranges within the generator's 64-chord limit when possible.
        let beats_per_bar =
            f64::from(project.time_signature[0]) * 4.0 / f64::from(project.time_signature[1]);
        settings.bars_per_chord = ((section.length_beats / beats_per_bar / 64.0).ceil() as u8)
            .clamp(settings.bars_per_chord, 4);
        let mut preview = crate::harmony::generate(&next, &settings)?;
        if let Some(candidate) = preview.candidates.first_mut() {
            let key = candidate.key.clone();
            if let Some(last) = candidate.chords.last_mut().filter(|event| !event.locked) {
                let (root, quality) = match section.design.ending {
                    SectionEnding::Open => (
                        (key.root + 7) % 12,
                        if matches!(
                            key.mode,
                            crate::harmony::TonalMode::Major | crate::harmony::TonalMode::Minor
                        ) {
                            crate::harmony::ChordQuality::Dominant7
                        } else {
                            crate::harmony::diatonic_quality(key.mode, 4, true)
                        },
                    ),
                    SectionEnding::Soft => {
                        (key.root, crate::harmony::tonic_quality(key.mode, true))
                    }
                    SectionEnding::Strong => {
                        (key.root, crate::harmony::tonic_quality(key.mode, false))
                    }
                };
                crate::harmony::correct_chord(last, root, quality, &key)?;
                last.chord.as_mut().unwrap().explanation = format!(
                    "{} for this section in {}. Source parts and locked chords are retained.",
                    section.design.ending.name(),
                    key.name()
                );
            }
            crate::harmony::rescore_candidate(&next, &settings, candidate)?;
        }
        let instrument = project
            .tracks
            .iter()
            .find(|track| track.kind == TrackKind::Midi && track.has_instrument())
            .map(|track| track.id);
        let protected: Vec<_> = next
            .tracks
            .iter()
            .filter(|track| {
                track
                    .role
                    .as_deref()
                    .is_some_and(|role| role.eq_ignore_ascii_case("harmony"))
            })
            .flat_map(|track| &track.clips)
            .filter(|clip| {
                (clip.locked || source_is_protected(&next, clip))
                    && clip.start_beat >= start_beat
                    && clip.start_beat < end_beat
            })
            .map(|clip| (clip.start_beat, clip.end_beat()))
            .collect();
        let (mut generated, harmony_track) =
            crate::harmony::apply_candidate(&next, &preview, 0, instrument)?;
        // A protected copied harmony part already supplies these notes. Do not
        // double its voices when making the separate generated chord layer.
        if !protected.is_empty()
            && let Some(track) = generated.find_track_mut(harmony_track)
        {
            for clip in &mut track.clips {
                if let ClipContent::Midi { notes } = &mut clip.content {
                    let original = std::mem::take(notes);
                    for note in original {
                        let mut fragments = vec![(
                            clip.start_beat + note.start_beat,
                            clip.start_beat + note.start_beat + note.length_beats,
                        )];
                        for &(protected_start, protected_end) in &protected {
                            fragments = fragments
                                .into_iter()
                                .flat_map(|(from, to)| {
                                    if !overlaps(from, to, protected_start, protected_end) {
                                        return vec![(from, to)];
                                    }
                                    let mut retained = Vec::new();
                                    if from < protected_start - EPS {
                                        retained.push((from, protected_start));
                                    }
                                    if to > protected_end + EPS {
                                        retained.push((protected_end, to));
                                    }
                                    retained
                                })
                                .collect();
                        }
                        for (from, to) in fragments {
                            let mut retained = note.clone();
                            retained.start_beat = from - clip.start_beat;
                            retained.length_beats = to - from;
                            notes.push(retained);
                        }
                    }
                    notes.sort_by(|a, b| {
                        a.start_beat
                            .total_cmp(&b.start_beat)
                            .then(a.pitch.cmp(&b.pitch))
                    });
                }
            }
        }
        next = generated;
    }
    next.validate()?;
    Ok((next, id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Note;

    fn section(start: f64, length: f64) -> SongSection {
        SongSection {
            id: Uuid::new_v4(),
            name: "Verse".into(),
            start_beat: start,
            length_beats: length,
            locked: false,
            design: SectionDesign::default(),
        }
    }
    fn note(start: f64, length: f64) -> Note {
        Note {
            pitch: 60,
            start_beat: start,
            length_beats: length,
            velocity: 0.75,
            string_position: None,
        }
    }
    #[test]
    fn legacy_sections_and_partial_design_use_defaults() {
        let legacy: SongSection =
            serde_json::from_str(r#"{"name":"Verse","start_beat":0,"length_beats":16}"#).unwrap();
        assert!(!legacy.locked);
        assert_eq!(legacy.design, SectionDesign::default());
        let design: SectionDesign = serde_json::from_str(r#"{"energy":0.9}"#).unwrap();
        assert_eq!(design.tension, 0.4);
        assert_eq!(design.energy, 0.9);
    }
    #[test]
    fn validates_finite_design_references_and_cycles() {
        let mut a = section(0.0, 4.0);
        let mut b = section(4.0, 4.0);
        b.design.parent = Some(a.id);
        assert!(validate_sections(&[a.clone(), b.clone()]).is_ok());
        a.design.parent = Some(b.id);
        assert!(
            validate_sections(&[a.clone(), b])
                .unwrap_err()
                .contains("cycle")
        );
        a.design.parent = Some(Uuid::new_v4());
        assert!(
            validate_sections(&[a.clone()])
                .unwrap_err()
                .contains("parent")
        );
        a.design.parent = None;
        a.design.energy = f32::NAN;
        assert!(validate_sections(&[a]).is_err());
    }
    #[test]
    fn exact_copy_keeps_sources_offsets_locks_and_all_original_content() {
        let mut project = Project::new();
        let mut source = section(2.0, 4.0);
        source.locked = true;
        let source_id = source.id;
        project.sections.push(source);
        let midi = project.add_track(TrackKind::Midi);
        let mut clip = Clip::midi(
            "Edited MIDI",
            0.0,
            10.0,
            vec![note(0.0, 4.0), note(5.0, 4.0), note(9.0, 1.0)],
        );
        clip.locked = true;
        let midi_id = clip.id;
        project.find_track_mut(midi).unwrap().clips.push(clip);
        let audio = project.add_track(TrackKind::Audio);
        let mut wav = Clip::midi("Immutable WAV", 1.0, 7.0, vec![]);
        wav.content = ClipContent::Audio {
            path: "guitar.wav".into(),
            peaks: vec![0.8],
            source_duration_seconds: 20.0,
        };
        wav.source_offset_beats = 3.0;
        project
            .find_track_mut(audio)
            .unwrap()
            .clips
            .push(wav.clone());
        project.harmony.push(HarmonyEvent {
            id: Uuid::new_v4(),
            name: "C".into(),
            start_beat: 0.0,
            length_beats: 8.0,
            locked: true,
            chord: None,
        });
        let snapshot = serde_json::to_value(&project).unwrap();
        let (copy, id) =
            duplicate_section(&project, source_id, 16.0, SectionVariation::Exact).unwrap();
        assert_eq!(serde_json::to_value(&project).unwrap(), snapshot);
        assert_eq!(
            serde_json::to_value(&copy.tracks[0].clips[0]).unwrap(),
            snapshot["tracks"][0]["clips"][0]
        );
        let copied = &copy.tracks[0].clips[1];
        assert_ne!(copied.id, midi_id);
        assert_eq!(copied.source_clip, Some(midi_id));
        assert!(copied.locked);
        assert_eq!(copied.start_beat, 16.0);
        assert_eq!(copied.source_offset_beats, 2.0);
        assert_eq!(
            copied
                .effective_notes()
                .iter()
                .map(|note| (note.start_beat, note.length_beats))
                .collect::<Vec<_>>(),
            vec![(0.0, 2.0), (3.0, 1.0)]
        );
        assert_eq!(copy.tracks[1].clips[1].source_offset_beats, 4.0);
        assert_eq!(
            serde_json::to_value(&copy.tracks[1].clips[1].content).unwrap(),
            serde_json::to_value(wav.content).unwrap()
        );
        let duplicated = copy
            .sections
            .iter()
            .find(|section| section.id == id)
            .unwrap();
        assert_eq!(duplicated.design.parent, Some(source_id));
        assert!(!duplicated.locked);
        assert_eq!(copy.harmony[1].start_beat, 16.0);
        assert_eq!(copy.harmony[1].length_beats, 4.0);
        assert!(copy.harmony[1].locked);
        copy.validate().unwrap();
    }
    #[test]
    fn variations_are_seeded_preserve_pitch_and_respect_chord_and_clip_locks() {
        let mut project = Project::new();
        let source = section(0.0, 4.0);
        let id = source.id;
        project.sections.push(source);
        let track = project.add_track(TrackKind::Midi);
        project
            .find_track_mut(track)
            .unwrap()
            .clips
            .push(Clip::midi(
                "Original",
                0.0,
                4.0,
                vec![note(0.0, 1.0), note(2.0, 1.0)],
            ));
        project.harmony.push(HarmonyEvent {
            id: Uuid::new_v4(),
            name: "C".into(),
            start_beat: 0.0,
            length_beats: 1.0,
            locked: true,
            chord: None,
        });
        let (a, _) = duplicate_section(&project, id, 8.0, SectionVariation::Moderate).unwrap();
        let (b, _) = duplicate_section(&project, id, 8.0, SectionVariation::Moderate).unwrap();
        let original = project.tracks[0].clips[0].effective_notes();
        let changed = a.tracks[0].clips[1].effective_notes();
        assert_eq!(changed, b.tracks[0].clips[1].effective_notes());
        assert_eq!(original[0], changed[0]);
        assert_eq!(original[1].pitch, changed[1].pitch);
        assert_eq!(original[1].start_beat, changed[1].start_beat);
        assert_ne!(original[1].velocity, changed[1].velocity);
        project.tracks[0].clips[0].locked = true;
        let (locked, _) = duplicate_section(&project, id, 8.0, SectionVariation::Moderate).unwrap();
        assert_eq!(original, locked.tracks[0].clips[1].effective_notes());
        assert!(duplicate_section(&project, id, 1.0, SectionVariation::Exact).is_err());
        assert!(duplicate_section(&project, id, f64::INFINITY, SectionVariation::Exact).is_err());
    }
    #[test]
    fn explicit_reharmonization_creates_real_chord_midi_and_retains_source_editing() {
        let mut project = Project::new();
        let source = section(0.0, 8.0);
        let id = source.id;
        project.sections.push(source);
        let track = project.add_track(TrackKind::Midi);
        project
            .find_track_mut(track)
            .unwrap()
            .clips
            .push(Clip::midi(
                "Edited melody",
                0.0,
                8.0,
                vec![note(0.0, 2.0), note(4.0, 2.0)],
            ));
        let snapshot = serde_json::to_value(&project.tracks[0].clips[0]).unwrap();
        let (copy, _) =
            duplicate_section(&project, id, 16.0, SectionVariation::Reharmonize).unwrap();
        assert_eq!(
            serde_json::to_value(&copy.tracks[0].clips[0]).unwrap(),
            snapshot
        );
        assert_eq!(copy.tracks[0].clips.len(), 2);
        assert!(
            copy.harmony
                .iter()
                .any(|event| event.chord.is_some() && event.start_beat >= 16.0)
        );
        assert!(
            copy.tracks
                .iter()
                .any(|track| track.role.as_deref() == Some("Harmony")
                    && !track.clips[0].effective_notes().is_empty())
        );
        copy.validate().unwrap();
    }

    #[test]
    fn tempo_changes_preserve_the_exact_audio_fragment_in_seconds() {
        let mut project = Project::new();
        project.tempo_map = vec![
            crate::tempo::TempoPoint {
                id: Uuid::new_v4(),
                beat: 0.0,
                bpm: 60.0,
                curve: crate::tempo::TempoCurve::Step,
            },
            crate::tempo::TempoPoint {
                id: Uuid::new_v4(),
                beat: 8.0,
                bpm: 120.0,
                curve: crate::tempo::TempoCurve::Step,
            },
        ];
        let source = section(2.0, 4.0);
        let id = source.id;
        project.sections.push(source);
        let track = project.add_track(TrackKind::Audio);
        let mut clip = Clip::midi("WAV fragment", 0.0, 8.0, vec![]);
        clip.content = ClipContent::Audio {
            path: "original.wav".into(),
            peaks: vec![],
            source_duration_seconds: 12.0,
        };
        clip.source_offset_beats = 1.0;
        project.find_track_mut(track).unwrap().clips.push(clip);
        let (copy, _) = duplicate_section(&project, id, 16.0, SectionVariation::Exact).unwrap();
        let clip = &copy.tracks[0].clips[1];
        assert_eq!(clip.source_offset_beats, 5.0);
        assert_eq!(clip.length_beats, 8.0);
        assert_eq!(
            copy.seconds_between(clip.start_beat, clip.end_beat()),
            project.seconds_between(2.0, 6.0)
        );
    }

    #[test]
    fn copied_idea_retains_editorial_context_and_marks_analysis_as_stale() {
        let mut project = Project::new();
        let source = section(0.0, 4.0);
        let id = source.id;
        project.sections.push(source);
        let track = project.add_track(TrackKind::Idea);
        let mut clip = Clip::midi("Recorded idea", 0.0, 4.0, vec![]);
        clip.content = ClipContent::Audio {
            path: "idea.wav".into(),
            peaks: vec![],
            source_duration_seconds: 2.0,
        };
        let clip_id = clip.id;
        project.find_track_mut(track).unwrap().role = Some("Melody".into());
        project
            .find_track_mut(track)
            .unwrap()
            .clips
            .push(clip.clone());
        let signature = crate::ideas::source_signature(&project, &clip, "Melody");
        let raw = project.ensure_raw_idea(clip_id);
        raw.settings.section = Some(id);
        raw.settings.locked = true;
        raw.analysis = Some(crate::ideas::IdeaAnalysis {
            signature,
            detector_version: crate::ideas::DETECTOR_VERSION,
            source_length_beats: 4.0,
            role: "Melody".into(),
            raw_notes: vec![],
            notes: vec![],
            observations: vec![],
            phrases: vec![],
            confidence: 0.0,
            warnings: vec![],
        });
        let (copy, copied_section) =
            duplicate_section(&project, id, 8.0, SectionVariation::Small).unwrap();
        let copied_clip = &copy.tracks[0].clips[1];
        let copied_idea = copy.raw_idea(copied_clip.id).unwrap();
        assert!(copied_idea.settings.locked);
        assert_eq!(copied_idea.settings.section, Some(copied_section));
        assert_ne!(
            copied_idea.analysis.as_ref().unwrap().signature,
            crate::ideas::source_signature(&copy, copied_clip, "Melody")
        );
        assert_eq!(copy.raw_idea(clip_id), project.raw_idea(clip_id));
        copy.validate().unwrap();
    }

    #[test]
    fn modal_section_variation_preserves_tonic_quality_and_open_fifth_color() {
        use crate::harmony::{ChordQuality, HarmonyGenre, TonalMode};
        for (mode, strong, soft, open) in [
            (
                TonalMode::Dorian,
                ChordQuality::Minor,
                ChordQuality::Minor7,
                ChordQuality::Minor7,
            ),
            (
                TonalMode::Mixolydian,
                ChordQuality::Major,
                ChordQuality::Dominant7,
                ChordQuality::Minor7,
            ),
            (
                TonalMode::Lydian,
                ChordQuality::Major,
                ChordQuality::Major7,
                ChordQuality::Major7,
            ),
        ] {
            for (ending, expected) in [
                (SectionEnding::Strong, strong),
                (SectionEnding::Soft, soft),
                (SectionEnding::Open, open),
            ] {
                let mut project = Project::new();
                let mut source = section(0.0, 4.0);
                source.design.ending = ending;
                let id = source.id;
                project.sections.push(source);
                project.harmony_generation.auto_key = false;
                project.harmony_generation.tonal_mode = mode;
                project.harmony_generation.genre = HarmonyGenre::JapaneseMathRock;
                let (generated, _) =
                    duplicate_section(&project, id, 8.0, SectionVariation::NewFunction).unwrap();
                let chord = generated.harmony.last().unwrap().chord.as_ref().unwrap();
                assert_eq!(chord.quality, expected, "{mode:?} {ending:?}");
                assert_eq!(
                    chord.root,
                    if ending == SectionEnding::Open { 7 } else { 0 }
                );
                generated.validate().unwrap();
            }
        }
    }

    #[test]
    fn explicit_generation_uses_section_ending_and_respects_locked_final_chord() {
        let mut project = Project::new();
        let mut source = section(0.0, 8.0);
        let id = source.id;
        source.design.ending = SectionEnding::Open;
        project.sections.push(source);
        let (open, _) =
            duplicate_section(&project, id, 16.0, SectionVariation::NewFunction).unwrap();
        let chord = open.harmony.last().unwrap().chord.as_ref().unwrap();
        assert_eq!(chord.root, 7);
        assert_eq!(chord.quality, crate::harmony::ChordQuality::Dominant7);
        project.harmony.push(HarmonyEvent {
            id: Uuid::new_v4(),
            name: "Dm".into(),
            start_beat: 4.0,
            length_beats: 4.0,
            locked: true,
            chord: None,
        });
        let (locked, _) =
            duplicate_section(&project, id, 16.0, SectionVariation::NewFunction).unwrap();
        let final_event = locked.harmony.last().unwrap();
        assert_eq!(final_event.name, "Dm");
        assert!(final_event.locked);
        assert_eq!(final_event.start_beat, 20.0);
        locked.validate().unwrap();
    }

    #[test]
    fn locked_harmony_midi_is_not_doubled_by_generated_alternative() {
        let mut project = Project::new();
        let source = section(0.0, 8.0);
        let id = source.id;
        project.sections.push(source);
        let track = project.add_track(TrackKind::Midi);
        let original = project.find_track_mut(track).unwrap();
        original.role = Some("Harmony".into());
        let mut locked = Clip::midi("Protected chord part", 0.0, 4.0, vec![note(0.0, 4.0)]);
        locked.locked = true;
        original.clips.push(locked.clone());
        let (copy, _) =
            duplicate_section(&project, id, 16.0, SectionVariation::Reharmonize).unwrap();
        assert_eq!(
            copy.tracks[0].clips[1].effective_notes(),
            locked.effective_notes()
        );
        let generated = copy.tracks.last().unwrap();
        assert!(
            generated.clips[0]
                .effective_notes()
                .iter()
                .all(|note| note.start_beat >= 4.0)
        );
        assert!(!generated.clips[0].effective_notes().is_empty());
        copy.validate().unwrap();
    }

    #[test]
    fn duplicate_section_copies_structure_aware_automation_points() {
        let mut project = Project::new();
        let track_id = project.add_track(TrackKind::Midi);
        let src = section(0.0, 8.0);
        let src_id = src.id;
        project.sections.push(src);
        let mut lane =
            crate::automation::AutomationLane::new(crate::automation::AutomationTarget::Volume);
        lane.insert_or_update_point(
            0.0,
            0.25,
            crate::automation::AutomationCurve::Linear,
            Some(src_id),
        );
        lane.insert_or_update_point(
            4.0,
            1.5,
            crate::automation::AutomationCurve::Linear,
            Some(src_id),
        );
        project.find_track_mut(track_id).unwrap().automation.push(lane);

        let (dup, dup_id) =
            duplicate_section(&project, src_id, 16.0, SectionVariation::Exact).unwrap();
        let track = dup.find_track(track_id).unwrap();
        assert!((track.automation[0].value_at(16.0, 1.0) - 0.25).abs() < 1e-5);
        assert!((track.automation[0].value_at(20.0, 1.0) - 1.5).abs() < 1e-5);
        assert!(track.automation[0]
            .points
            .iter()
            .any(|p| p.section == Some(dup_id) && (p.beat - 20.0).abs() < 1e-5));
        dup.validate().unwrap();
    }
}
