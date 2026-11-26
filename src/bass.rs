//! Deterministic, harmony-backed bass alternatives. Original MIDI and WAVs stay intact.
use crate::harmony::{ChordData, HarmonyGenre, parse_chord};
use crate::model::{Clip, ClipContent, Note, Project, Track, TrackKind};
use crate::strings::StringLayout;
use serde::{Deserialize, Serialize};
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicBool, Ordering};
use uuid::Uuid;

const EPS: f64 = 1e-7;
const MAX_NOTES: usize = 8192;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BassSettings {
    pub start_beat: f64,
    pub length_beats: f64,
    pub section: Option<Uuid>,
    pub genre: HarmonyGenre,
    pub activity: f32,
    pub color: f32,
    pub groove: f32,
    pub syncopation: f32,
    pub fill: f32,
    pub seed: u64,
    pub low_note: u8,
    pub high_note: u8,
    pub max_leap: u8,
    /// Existing MIDI bass track supplies the instrument, string layout and locked parts.
    pub target: Option<Uuid>,
    /// An analyzed Idea audio clip; interpreted corrections remain the reference.
    pub reference_source: Option<Uuid>,
    /// Soft contour/rhythm fidelity. Editorial locks remain hard constraints.
    pub reference_strength: f32,
}
impl Default for BassSettings {
    fn default() -> Self {
        Self {
            start_beat: 0.0,
            length_beats: 16.0,
            section: None,
            genre: HarmonyGenre::PostRock,
            activity: 0.45,
            color: 0.35,
            groove: 0.25,
            syncopation: 0.4,
            fill: 0.35,
            seed: 625147,
            low_note: 28,
            high_note: 67,
            max_leap: 12,
            target: None,
            reference_source: None,
            reference_strength: 0.75,
        }
    }
}
impl BassSettings {
    pub fn validate(&self) -> Result<(), String> {
        if !self.start_beat.is_finite()
            || !(0.0..=1_000_000.0).contains(&self.start_beat)
            || !self.length_beats.is_finite()
            || !(0.001..=4096.0).contains(&self.length_beats)
            || !(self.start_beat + self.length_beats).is_finite()
            || self.start_beat + self.length_beats <= self.start_beat
        {
            return Err(
                "Bass generation needs a finite positive range of at most 4096 beats".into(),
            );
        }
        if [
            self.activity,
            self.color,
            self.groove,
            self.syncopation,
            self.fill,
            self.reference_strength,
        ]
        .iter()
        .any(|v| !v.is_finite() || !(0.0..=1.0).contains(v))
        {
            return Err(
                "Bass activity, color, groove, syncopation, fill and reference strength must be between 0 and 1".into(),
            );
        }
        if !(12..=84).contains(&self.low_note)
            || !(12..=84).contains(&self.high_note)
            || self.low_note > self.high_note
            || !(1..=24).contains(&self.max_leap)
        {
            return Err("Choose an ordered bass register within MIDI 12–84 and a maximum leap of 1–24 semitones".into());
        }
        Ok(())
    }
}
#[derive(Clone, Debug)]
pub struct BassCandidate {
    pub name: String,
    /// Notes are local to the requested window, including preserved locked passages.
    pub notes: Vec<Note>,
    pub explanations: Vec<String>,
    /// Fraction of adjacent audible note transitions within the chosen maximum leap.
    /// This measures interval motion, never instrument timbre or subjective quality.
    pub playability: f32,
}
#[derive(Clone, Debug)]
pub struct BassPreview {
    pub signature: String,
    pub settings: BassSettings,
    pub candidates: Vec<BassCandidate>,
    pub warnings: Vec<String>,
}
#[derive(Clone)]
struct HarmonySpan {
    start: f64,
    end: f64,
    chord: ChordData,
}
#[derive(Clone)]
struct ProtectedSpan {
    start: f64,
    end: f64,
    source: Uuid,
    name: String,
    notes: Vec<Note>,
}

#[derive(Clone)]
struct ReferenceNote {
    note: Note,
    pitch_locked: bool,
    rhythm_locked: bool,
    fully_locked: bool,
}
#[derive(Clone)]
struct HummingReference {
    name: String,
    /// All times are local to the resolved bass range, never to the WAV asset.
    start: f64,
    end: f64,
    notes: Vec<ReferenceNote>,
    locked_rest_spans: Vec<(f64, f64)>,
    confidence: f32,
}

fn humming_reference(
    project: &Project,
    settings: &BassSettings,
) -> Result<Option<HummingReference>, String> {
    let Some(source) = settings.reference_source else {
        return Ok(None);
    };
    let (track, clip) = project
        .tracks
        .iter()
        .find_map(|track| {
            track
                .clips
                .iter()
                .find(|clip| clip.id == source)
                .map(|clip| (track, clip))
        })
        .ok_or("The humming reference no longer exists. Choose an analyzed Idea recording")?;
    if track.kind != TrackKind::Idea || !matches!(clip.content, ClipContent::Audio { .. }) {
        return Err(
            "Humming references must be audio recordings on an Idea layer. Analyze the Idea first"
                .into(),
        );
    }
    let role = track.role.as_deref().unwrap_or("Melody");
    if !crate::ideas::IdeaRole::classify(role).supports_pitch() {
        return Err("This Idea has an unpitched rhythm/drum role. Choose a pitched humming, melody or bass reference".into());
    }
    let idea = project.raw_idea(source).ok_or_else(|| {
        format!(
            "Analyze '{}' in Ideas before using it as a bass reference",
            clip.name
        )
    })?;
    let analysis = idea.analysis.as_ref().ok_or_else(|| {
        format!(
            "Analyze '{}' in Ideas before using it as a bass reference",
            clip.name
        )
    })?;
    idea.validate()?;
    if analysis.detector_version != crate::ideas::DETECTOR_VERSION
        || analysis.signature != crate::ideas::source_signature(project, clip, role)
    {
        return Err(format!(
            "'{}' has stale pitch evidence. Re-analyze its current timing, tempo and role in Ideas",
            clip.name
        ));
    }
    let origin = settings.start_beat;
    let window_end = origin + settings.length_beats;
    let start = clip.start_beat.max(origin);
    let end = clip.end_beat().min(window_end);
    if end <= start + EPS {
        return Err("The humming recording does not overlap the selected bass section/range. Move the range or choose another Idea".into());
    }
    let mut notes = Vec::new();
    let mut locked_rest_spans = Vec::new();
    for (index, original) in analysis.notes.iter().enumerate() {
        let absolute_start = clip.start_beat + original.start_beat;
        let absolute_end = absolute_start + original.length_beats;
        let a = absolute_start.max(start);
        let b = absolute_end.min(end);
        if b <= a {
            continue;
        }
        if original.velocity <= 0.0 {
            if clip.locked
                || idea.settings.note_locked(index, original)
                || idea.settings.lock_rhythm
            {
                locked_rest_spans.push((a - origin, b - origin));
            }
            continue;
        }
        let mut note = original.clone();
        note.start_beat = if a == absolute_start {
            (clip.start_beat - origin) + original.start_beat
        } else {
            a - origin
        };
        note.length_beats = if a == absolute_start && b == absolute_end {
            original.length_beats
        } else {
            b - a
        };
        // An interpretation is already relative to the analyzed clip window.
        // source_offset_beats was consumed by the analysis job, not again here.
        let full_lock = clip.locked || idea.settings.note_locked(index, original);
        notes.push(ReferenceNote {
            note,
            pitch_locked: full_lock || idea.settings.lock_pitch,
            rhythm_locked: full_lock || idea.settings.lock_rhythm,
            fully_locked: full_lock,
        });
    }
    if notes.is_empty() {
        return Err(format!(
            "'{}' has no audible interpreted pitches in this bass range. Review its detected notes in Ideas",
            clip.name
        ));
    }
    if notes.len() > MAX_NOTES {
        return Err(
            "Humming reference exceeds 8192 notes. Select a smaller bass section/range".into(),
        );
    }
    if clip.locked || idea.settings.locked || idea.settings.lock_rhythm {
        locked_rest_spans.push((start - origin, end - origin));
    } else {
        for phrase in &idea.settings.locked_phrases {
            let a = (clip.start_beat + phrase.start_beat).max(start);
            let b = (clip.start_beat + phrase.end_beat).min(end);
            if b > a {
                locked_rest_spans.push((a - origin, b - origin));
            }
        }
    }
    Ok(Some(HummingReference {
        name: clip.name.clone(),
        start: start - origin,
        end: end - origin,
        notes,
        locked_rest_spans,
        confidence: analysis.confidence,
    }))
}

/// Actual saved interpreted notes, aligned to a section/range for contour display.
/// This never invokes a detector, quantizes evidence or changes the source WAV.
pub fn reference_preview(project: &Project, settings: &BassSettings) -> Result<Vec<Note>, String> {
    let settings = context(project, settings)?;
    Ok(humming_reference(project, &settings)?
        .map(|reference| {
            reference
                .notes
                .into_iter()
                .map(|entry| entry.note)
                .collect()
        })
        .unwrap_or_default())
}

fn context(project: &Project, settings: &BassSettings) -> Result<BassSettings, String> {
    settings.validate()?;
    let mut resolved = settings.clone();
    if let Some(id) = settings.section {
        let section = project
            .sections
            .iter()
            .find(|section| section.id == id)
            .ok_or("The selected bass section no longer exists")?;
        resolved.start_beat = section.start_beat;
        resolved.length_beats = section.length_beats;
        resolved.validate()?;
    }
    if let Some(id) = settings.target {
        project
            .find_track(id)
            .filter(|track| {
                track.kind == TrackKind::Midi
                    && (!track.has_instrument() || track.has_pitched_instrument())
            })
            .ok_or("The selected bass source must be a pitched MIDI track")?;
    }
    Ok(resolved)
}
fn section_intent(project: &Project, settings: &BassSettings) -> Option<(f32, f32)> {
    let section = project
        .sections
        .iter()
        .find(|section| Some(section.id) == settings.section)?;
    Some((section.design.bass_activity, section.design.energy))
}
fn layout(project: &Project, target: Option<Uuid>) -> Option<StringLayout> {
    let track = project.find_track(target?)?;
    track.string_layout.clone().or_else(|| {
        track
            .plugin
            .as_ref()
            .and_then(|plugin| crate::strings::noctave_default_layout(&plugin.class_id))
    })
}
/// Only musical dependencies invalidate suggestions; mixing and opaque VST editor edits do not.
pub fn input_signature(project: &Project, settings: &BassSettings) -> String {
    let resolved = context(project, settings).unwrap_or_else(|_| settings.clone());
    let start = resolved.start_beat;
    let end = start + resolved.length_beats;
    let harmony: Vec<_> = project
        .harmony
        .iter()
        .filter(|event| event.start_beat < end && event.start_beat + event.length_beats > start)
        .collect();
    let target = settings.target.and_then(|id| project.find_track(id));
    let locks: Vec<_> = target
        .into_iter()
        .flat_map(|track| track.clips.iter())
        .filter(|clip| clip.locked && clip.start_beat < end && clip.end_beat() > start)
        .collect();
    let target_identity = target.map(|track| (track.id, track.kind));
    let bytes = serde_json::to_vec(&(
        &resolved,
        resolved.start_beat,
        resolved.length_beats,
        project.time_signature,
        harmony,
        locks,
        target_identity,
        layout(project, settings.target),
        section_intent(project, settings),
        settings.reference_source.and_then(|id| {
            project.tracks.iter().find_map(|track| {
                track.clips.iter().find(|clip| clip.id == id).map(|clip| {
                    let role = track.role.as_deref().unwrap_or("Melody");
                    (
                        track.id,
                        track.kind,
                        clip.id,
                        clip.start_beat,
                        clip.length_beats,
                        clip.source_offset_beats,
                        role,
                        crate::ideas::source_signature(project, clip, role),
                        project.raw_idea(id),
                    )
                })
            })
        }),
    ))
    .unwrap_or_default();
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hash);
    format!("bass-v2-{:016x}", hash.finish())
}
fn harmony_spans(project: &Project, settings: &BassSettings) -> Result<Vec<HarmonySpan>, String> {
    let start = settings.start_beat;
    let end = start + settings.length_beats;
    let mut spans = Vec::new();
    for event in &project.harmony {
        if event.start_beat >= end || event.start_beat + event.length_beats <= start {
            continue;
        }
        let parsed = parse_chord(&event.name)
            .map_err(|error| format!("Bass needs supported harmony: {error}"))?;
        let chord = if let Some(chord) = &event.chord {
            chord.validate()?;
            if chord.root != parsed.root
                || chord.quality != parsed.quality
                || chord.notes.first().map(|pitch| pitch % 12)
                    != parsed.notes.first().map(|pitch| pitch % 12)
            {
                return Err(format!(
                    "Chord '{}' disagrees with its typed harmony data",
                    event.name
                ));
            }
            chord.clone()
        } else {
            parsed
        };
        spans.push(HarmonySpan {
            start: event.start_beat.max(start),
            end: (event.start_beat + event.length_beats).min(end),
            chord,
        });
    }
    spans.sort_by(|a, b| a.start.total_cmp(&b.start));
    let mut cursor = start;
    for span in &spans {
        if span.start > cursor + EPS {
            return Err(format!(
                "Harmony has a gap at beat {cursor:0.3}. Add or generate chords for the entire bass range"
            ));
        }
        if span.start < cursor - EPS {
            return Err(
                "Bass needs one unambiguous chord at a time; resolve overlapping harmony events"
                    .into(),
            );
        }
        cursor = span.end;
    }
    if cursor < end - EPS {
        return Err(format!(
            "Harmony has a gap at beat {cursor:0.3}. Add or generate chords for the entire bass range"
        ));
    }
    Ok(spans)
}
fn protected_spans(
    project: &Project,
    settings: &BassSettings,
) -> Result<Vec<ProtectedSpan>, String> {
    let Some(track) = settings.target.and_then(|id| project.find_track(id)) else {
        return Ok(vec![]);
    };
    let start = settings.start_beat;
    let end = start + settings.length_beats;
    let mut spans = Vec::new();
    for clip in &track.clips {
        if !clip.locked || clip.start_beat >= end || clip.end_beat() <= start {
            continue;
        }
        if !matches!(clip.content, ClipContent::Midi { .. }) {
            return Err("Bass can preserve only MIDI locked passages on its source track".into());
        }
        let lo = clip.start_beat.max(start);
        let hi = clip.end_beat().min(end);
        let mut notes: Vec<Note> = clip
            .effective_notes()
            .into_iter()
            .filter_map(|mut note| {
                let a = (clip.start_beat + note.start_beat).max(lo);
                let b = (clip.start_beat + note.start_beat + note.length_beats).min(hi);
                if b <= a {
                    return None;
                }
                note.start_beat = a - start;
                note.length_beats = b - a;
                Some(note)
            })
            .collect();
        notes.sort_by(|a, b| {
            a.start_beat
                .total_cmp(&b.start_beat)
                .then(a.pitch.cmp(&b.pitch))
        });
        spans.push(ProtectedSpan {
            start: lo,
            end: hi,
            source: clip.id,
            name: clip.name.clone(),
            notes,
        });
    }
    spans.sort_by(|a, b| a.start.total_cmp(&b.start));
    if spans
        .windows(2)
        .any(|pair| pair[0].end > pair[1].start + EPS)
    {
        return Err(
            "Overlapping locked bass clips are ambiguous. Resolve their overlap before generating"
                .into(),
        );
    }
    let mut notes: Vec<_> = spans
        .iter()
        .flat_map(|span| span.notes.iter())
        .filter(|note| note.velocity > 0.0)
        .collect();
    notes.sort_by(|a, b| a.start_beat.total_cmp(&b.start_beat));
    if notes
        .windows(2)
        .any(|pair| pair[0].start_beat + pair[0].length_beats > pair[1].start_beat + EPS)
    {
        return Err("Locked bass contains simultaneous notes. Preserve it as source MIDI or make the locked passage monophonic before generation".into());
    }
    if spans.iter().map(|span| span.notes.len()).sum::<usize>() > MAX_NOTES {
        return Err("Locked bass exceeds the 8192-note generation limit".into());
    }
    Ok(spans)
}

#[derive(Clone, Copy)]
struct Profile {
    step: f64,
    density: f32,
    gate: f64,
    root: f32,
    sustain: f64,
    description: &'static str,
}
fn profile(genre: HarmonyGenre) -> Profile {
    match genre {
        HarmonyGenre::ModernMetal => Profile {
            step: 0.25,
            density: 0.48,
            gate: 0.68,
            root: 0.86,
            sustain: 0.5,
            description: "Tight low roots, short attacks and controlled sixteenth-note bursts",
        },
        HarmonyGenre::Djent => Profile {
            step: 0.25,
            density: 0.52,
            gate: 0.52,
            root: 0.89,
            sustain: 0.25,
            description: "Displaced low-root accents, clipped gates and irregular sixteenth-note rests",
        },
        HarmonyGenre::Shoegaze => Profile {
            step: 0.5,
            density: 0.20,
            gate: 0.99,
            root: 0.68,
            sustain: 2.0,
            description: "Long connected low notes with spacious chord-tone movement",
        },
        HarmonyGenre::PostRock => Profile {
            step: 0.5,
            density: 0.30,
            gate: 0.95,
            root: 0.72,
            sustain: 1.5,
            description: "Patient root anchors, open space and gradual melodic movement",
        },
        HarmonyGenre::JRock => Profile {
            step: 0.25,
            density: 0.62,
            gate: 0.90,
            root: 0.57,
            sustain: 0.5,
            description: "Driving eighths, chord tones and energetic phrase-end connections",
        },
        HarmonyGenre::JapaneseMathRock => Profile {
            step: 0.25,
            density: 0.44,
            gate: 0.73,
            root: 0.60,
            sustain: 0.75,
            description: "Spaced root anchors and short chord-tone connections beneath shifting harmony",
        },
        HarmonyGenre::Pop => Profile {
            step: 0.5,
            density: 0.42,
            gate: 0.80,
            root: 0.78,
            sustain: 1.0,
            description: "Clear roots, supportive fifths and economical offbeat pickups",
        },
    }
}
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        let mut v = self.0;
        v = (v ^ (v >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        v = (v ^ (v >> 27)).wrapping_mul(0x94D049BB133111EB);
        v ^ (v >> 31)
    }
    fn unit(&mut self) -> f32 {
        (self.next() >> 40) as f32 / 16777216.0
    }
}
fn nearest(
    pc: u8,
    previous: Option<u8>,
    settings: &BassSettings,
    layout: Option<&StringLayout>,
) -> Option<u8> {
    let anchor = previous.unwrap_or(settings.low_note);
    (settings.low_note..=settings.high_note)
        .filter(|pitch| pitch % 12 == pc % 12)
        .filter(|pitch| previous.is_none_or(|prev| prev.abs_diff(*pitch) <= settings.max_leap))
        .filter(|pitch| layout.is_none_or(|layout| !layout.positions_for_pitch(*pitch).is_empty()))
        .min_by_key(|pitch| (pitch.abs_diff(anchor), *pitch))
}
fn motion_metric(notes: &[Note], max_leap: u8) -> f32 {
    let pitches: Vec<_> = notes
        .iter()
        .filter(|note| note.velocity > 0.0)
        .map(|note| note.pitch)
        .collect();
    if pitches.len() < 2 {
        return 1.0;
    }
    pitches
        .windows(2)
        .filter(|pair| pair[0].abs_diff(pair[1]) <= max_leap)
        .count() as f32
        / (pitches.len() - 1) as f32
}
fn cancelled(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Relaxed) {
        Err("Bass generation cancelled".into())
    } else {
        Ok(())
    }
}

fn reference_locks_match(reference: &HummingReference, notes: &[Note]) -> Result<(), String> {
    for entry in &reference.notes {
        if !entry.pitch_locked && !entry.rhythm_locked {
            continue;
        }
        let original = &entry.note;
        let matching = notes.iter().find(|note| {
            (note.start_beat - original.start_beat).abs() < EPS
                && (note.length_beats - original.length_beats).abs() < EPS
        });
        let Some(matching) = matching else {
            return Err("A locked humming note/timing conflicts with the generated bass or locked MIDI. Unlock the conflicting Idea passage or change the bass range".into());
        };
        if entry.pitch_locked && matching.pitch != original.pitch
            || entry.fully_locked
                && (matching.velocity != original.velocity
                    || original.string_position.is_some()
                        && matching.string_position != original.string_position)
        {
            return Err("A locked humming pitch/correction was changed. Unlock that Idea note or widen the bass register and leap limit".into());
        }
    }
    for &(start, end) in &reference.locked_rest_spans {
        for note in notes
            .iter()
            .filter(|note| note.start_beat < end && note.start_beat + note.length_beats > start)
        {
            if !reference.notes.iter().any(|entry| {
                (entry.note.start_beat - note.start_beat).abs() < EPS
                    && (entry.note.length_beats - note.length_beats).abs() < EPS
            }) {
                return Err("Locked humming rhythm/phrase rests conflict with another bass passage. Unlock the conflicting source before generating".into());
            }
        }
    }
    Ok(())
}

#[derive(Clone)]
struct ReferenceEvent {
    note: Note,
    reference: Option<usize>,
    target_locked: bool,
}

/// Dynamic programming maps a hummed contour into playable chord tones without
/// greedily painting the next protected pitch into an unreachable corner.
#[allow(clippy::too_many_arguments)]
fn refine_reference(
    candidate: &mut BassCandidate,
    reference: &HummingReference,
    settings: &BassSettings,
    spans: &[HarmonySpan],
    protected: &[ProtectedSpan],
    layout: Option<&StringLayout>,
    index: usize,
    cancel: &AtomicBool,
) -> Result<Vec<String>, String> {
    let strength = settings.reference_strength;
    let p = profile(settings.genre);
    let mut rng = Rng(settings.seed ^ (index as u64 + 9).wrapping_mul(0xA24BAED4963EE407));
    let mut events = Vec::<ReferenceEvent>::new();
    let mut warnings = Vec::new();
    for note in &candidate.notes {
        let target_locked = protected.iter().any(|span| span.notes.contains(note));
        if target_locked {
            events.push(ReferenceEvent {
                note: note.clone(),
                reference: None,
                target_locked,
            });
            continue;
        }
        let mut note = note.clone();
        if note.start_beat < reference.start {
            note.length_beats = note.length_beats.min(reference.start - note.start_beat);
        } else if note.start_beat < reference.end {
            // Lower strengths retain some genre-generated movement in the gaps.
            if rng.unit() < strength
                || reference
                    .locked_rest_spans
                    .iter()
                    .any(|&(a, b)| note.start_beat < b && note.start_beat + note.length_beats > a)
            {
                continue;
            }
        }
        if note.length_beats > 0.0 {
            events.push(ReferenceEvent {
                note,
                reference: None,
                target_locked: false,
            });
        }
    }
    for (note_index, entry) in reference.notes.iter().enumerate() {
        cancelled(cancel)?;
        let hard = entry.pitch_locked || entry.rhythm_locked;
        if !hard && strength < 1.0 && rng.unit() > 0.35 + strength * 0.65 {
            continue;
        }
        let mut note = entry.note.clone();
        if !entry.rhythm_locked && !entry.pitch_locked && strength < 1.0 {
            let grid = (note.start_beat / p.step).round() * p.step;
            note.start_beat = (grid * f64::from(1.0 - strength)
                + note.start_beat * f64::from(strength))
            .clamp(reference.start, reference.end);
            let gate = (note.length_beats / p.step).round().max(1.0) * p.step * p.gate;
            note.length_beats = (gate * f64::from(1.0 - strength)
                + note.length_beats * f64::from(strength))
            .min(reference.end - note.start_beat);
        }
        if note.length_beats <= 0.0 {
            continue;
        }
        if let Some(span) = protected.iter().find(|span| {
            settings.start_beat + note.start_beat < span.end
                && settings.start_beat + note.start_beat + note.length_beats > span.start
        }) {
            let same_music = |other: &Note| {
                other.pitch == note.pitch
                    && other.start_beat == note.start_beat
                    && other.length_beats == note.length_beats
                    && other.velocity == note.velocity
                    && note
                        .string_position
                        .is_none_or(|position| other.string_position == Some(position))
            };
            if hard && !span.notes.iter().any(same_music) {
                return Err("Locked humming and locked bass MIDI disagree. Unlock the conflicting passage or choose a different range".into());
            }
            if hard {
                // One identical event is sufficient for both locked sources.
                if let Some(event) = events.iter_mut().find(|event| same_music(&event.note)) {
                    event.reference = Some(note_index);
                }
            } else {
                warnings.push("Existing locked bass MIDI takes precedence over overlapping unlocked humming notes".into());
            }
            continue;
        }
        // Source events reserve their full spans. Genre fills cannot replace the
        // hummed onset, sustain, or a protected correction at any strength.
        events.retain(|event| {
            event.target_locked
                || event.reference.is_some()
                || event.note.start_beat + event.note.length_beats <= note.start_beat
                || event.note.start_beat >= note.start_beat + note.length_beats
        });
        events.push(ReferenceEvent {
            note,
            reference: Some(note_index),
            target_locked: false,
        });
    }
    events.sort_by(|a, b| a.note.start_beat.total_cmp(&b.note.start_beat));
    for i in 1..events.len() {
        if events[i - 1].note.start_beat + events[i - 1].note.length_beats
            > events[i].note.start_beat + EPS
        {
            let prior_hard = events[i - 1].target_locked
                || events[i - 1]
                    .reference
                    .is_some_and(|index| reference.notes[index].rhythm_locked);
            let current_hard = events[i].target_locked
                || events[i]
                    .reference
                    .is_some_and(|index| reference.notes[index].rhythm_locked);
            if prior_hard && current_hard {
                return Err("Protected humming timing overlaps protected bass MIDI. Change the range or explicitly unlock one passage".into());
            }
            if prior_hard {
                let end = events[i].note.start_beat + events[i].note.length_beats;
                events[i].note.start_beat =
                    events[i - 1].note.start_beat + events[i - 1].note.length_beats;
                events[i].note.length_beats = (end - events[i].note.start_beat).max(0.0);
            } else {
                events[i - 1].note.length_beats =
                    events[i].note.start_beat - events[i - 1].note.start_beat;
            }
        }
    }
    events.retain(|event| event.note.length_beats > 0.0);
    if events.len() > MAX_NOTES {
        return Err("Bass with humming reference exceeds 8192 notes. Shorten the range".into());
    }
    if events.is_empty() {
        return Err("No audible notes remain in this humming bass range".into());
    }
    let mut pitches: Vec<_> = reference
        .notes
        .iter()
        .map(|entry| entry.note.pitch)
        .collect();
    pitches.sort_unstable();
    let middle = f64::from(pitches[pitches.len() / 2]);
    let anchor = (f64::from(settings.low_note) + f64::from(settings.high_note)) * 0.5;
    let octave = ((anchor - middle) / 12.0).round() * 12.0;
    let mut choices = Vec::<Vec<u8>>::new();
    let mut desired = Vec::new();
    for event in &events {
        let entry = event.reference.map(|index| &reference.notes[index]);
        let hard_pitch = entry.is_some_and(|entry| entry.pitch_locked);
        let span = spans
            .iter()
            .find(|span| {
                settings.start_beat + event.note.start_beat >= span.start - EPS
                    && settings.start_beat + event.note.start_beat < span.end
            })
            .ok_or("A humming onset lies outside the supported harmony range")?;
        let mut chord_pcs: Vec<_> = span
            .chord
            .quality
            .intervals()
            .iter()
            .map(|interval| (span.chord.root + interval % 12) % 12)
            .collect();
        let held_chords: Vec<_> = spans
            .iter()
            .filter(|chord| {
                settings.start_beat + event.note.start_beat < chord.end
                    && settings.start_beat + event.note.start_beat + event.note.length_beats
                        > chord.start
            })
            .collect();
        if entry.is_some() {
            for chord in &held_chords {
                chord_pcs.retain(|pc| {
                    chord
                        .chord
                        .quality
                        .intervals()
                        .iter()
                        .any(|interval| (chord.chord.root + interval % 12) % 12 == *pc)
                });
            }
        }
        if hard_pitch && !chord_pcs.contains(&(event.note.pitch % 12)) {
            let conflict = held_chords
                .iter()
                .find(|chord| {
                    !chord.chord.quality.intervals().iter().any(|interval| {
                        (chord.chord.root + interval % 12) % 12 == event.note.pitch % 12
                    })
                })
                .copied()
                .unwrap_or(span);
            return Err(format!(
                "Locked humming pitch {} conflicts with {} at beat {:.3}. Correct the chord or unlock this Idea pitch",
                event.note.pitch,
                conflict.chord.name(),
                conflict
                    .start
                    .max(settings.start_beat + event.note.start_beat)
            ));
        }
        let eligible = |pitch: u8| {
            pitch >= settings.low_note
                && pitch <= settings.high_note
                && layout.is_none_or(|layout| !layout.positions_for_pitch(pitch).is_empty())
        };
        let options: Vec<_> = if event.target_locked {
            vec![event.note.pitch]
        } else if hard_pitch {
            if !eligible(event.note.pitch) {
                return Err("A locked humming pitch is outside the bass register/string layout. Widen the register, choose a compatible instrument, or unlock that pitch".into());
            }
            vec![event.note.pitch]
        } else {
            (settings.low_note..=settings.high_note)
                .filter(|pitch| {
                    eligible(*pitch)
                        && if entry.is_some() {
                            if settings.color <= 0.0 {
                                held_chords
                                    .iter()
                                    .all(|chord| pitch % 12 == chord.chord.root)
                            } else {
                                chord_pcs.contains(&(pitch % 12))
                            }
                        } else {
                            pitch % 12 == event.note.pitch % 12
                        }
                })
                .collect()
        };
        if options.is_empty() {
            return Err("Humming cannot fit its sustained chords, register and string layout. Review long source notes across chord changes, widen the register or change the instrument".into());
        }
        desired.push(if entry.is_some() && !hard_pitch {
            f64::from(event.note.pitch) + octave
        } else {
            f64::from(event.note.pitch)
        });
        choices.push(options);
    }
    let mut costs = vec![Vec::<f64>::new(); events.len()];
    let mut parents = vec![Vec::<usize>::new(); events.len()];
    for i in 0..events.len() {
        cancelled(cancel)?;
        for &pitch in &choices[i] {
            let source_cost = (f64::from(pitch) - desired[i]).abs()
                * if events[i].reference.is_some() {
                    0.25 + f64::from(strength) * 2.0
                } else {
                    0.3
                };
            let variation = f64::from(rng.unit()) * f64::from(1.0 - strength) * 1.5;
            let mut best = (f64::INFINITY, 0);
            if i == 0 {
                best = (source_cost + variation, 0);
            } else {
                for (j, &before) in choices[i - 1].iter().enumerate() {
                    if before.abs_diff(pitch) > settings.max_leap
                        && !(events[i - 1].target_locked && events[i].target_locked)
                    {
                        continue;
                    }
                    let contour =
                        if events[i - 1].reference.is_some() && events[i].reference.is_some() {
                            let expected = desired[i] - desired[i - 1];
                            let motion = f64::from(pitch) - f64::from(before);
                            (motion - expected).abs() * (0.15 + f64::from(strength) * 2.0)
                                + if motion.signum() != expected.signum() && expected.abs() > 0.0 {
                                    f64::from(strength) * 5.0
                                } else {
                                    0.0
                                }
                        } else {
                            f64::from(before.abs_diff(pitch)) * 0.03
                        };
                    let cost = costs[i - 1][j] + source_cost + contour + variation;
                    if cost < best.0 {
                        best = (cost, j);
                    }
                }
            }
            costs[i].push(best.0);
            parents[i].push(best.1);
        }
    }
    let mut selected = costs
        .last()
        .unwrap()
        .iter()
        .enumerate()
        .min_by(|a, b| a.1.total_cmp(b.1))
        .map(|(index, _)| index)
        .unwrap();
    if !costs.last().unwrap()[selected].is_finite() {
        return Err("Humming contour and protected pitches cannot fit the maximum bass leap. Increase Max leap/register or unlock the conflicting Idea passage".into());
    }
    let mut adapted = 0;
    for i in (0..events.len()).rev() {
        let pitch = choices[i][selected];
        if let Some(index) = events[i].reference {
            let entry = &reference.notes[index];
            if pitch % 12 != entry.note.pitch % 12 {
                adapted += 1;
            }
            if !entry.fully_locked {
                events[i].note.string_position =
                    layout.and_then(|layout| layout.positions_for_pitch(pitch).first().copied());
            }
        }
        events[i].note.pitch = pitch;
        selected = parents[i][selected];
    }
    candidate.notes = events.into_iter().map(|event| event.note).collect();
    reference_locks_match(reference, &candidate.notes)?;
    candidate.playability = motion_metric(&candidate.notes, settings.max_leap);
    candidate.explanations.push(format!("Humming '{}' · {:.0}% reference strength. Saved corrected contour is octave-mapped into bass chord tones; stronger reference retains more source onsets, durations and rests. Exact strength preserves timing within the source overlap.", reference.name, strength * 100.0));
    if adapted > 0 {
        warnings.push(format!("{adapted} unlocked humming pitch(es) were adjusted to the chord lane; exact reference strength preserves rhythm, while harmony/register/playability constrain pitches"));
    }
    if strength >= 0.75 {
        let reference_motion: Vec<_> = reference
            .notes
            .iter()
            .filter_map(|entry| {
                candidate
                    .notes
                    .iter()
                    .find(|note| (note.start_beat - entry.note.start_beat).abs() < EPS)
                    .map(|note| (entry.note.pitch, note.pitch))
            })
            .collect();
        if reference_motion.windows(2).any(|pair| {
            i16::from(pair[1].0) - i16::from(pair[0].0)
                != i16::from(pair[1].1) - i16::from(pair[0].1)
        }) {
            warnings.push("Part of the hummed interval contour was adjusted to satisfy chord, register or leap constraints. Review the actual MIDI before applying".into());
        }
    }
    Ok(warnings)
}
pub fn generate(project: &Project, settings: &BassSettings) -> Result<BassPreview, String> {
    generate_cancellable(project, settings, &AtomicBool::new(false))
}
pub fn generate_cancellable(
    project: &Project,
    settings: &BassSettings,
    cancel: &AtomicBool,
) -> Result<BassPreview, String> {
    cancelled(cancel)?;
    project.validate()?;
    let settings = context(project, settings)?;
    let spans = harmony_spans(project, &settings)?;
    let protected = protected_spans(project, &settings)?;
    let reference = humming_reference(project, &settings)?;
    let layout = layout(project, settings.target);
    let pitches: Vec<_> = (settings.low_note..=settings.high_note)
        .filter(|pitch| {
            layout
                .as_ref()
                .is_none_or(|layout| !layout.positions_for_pitch(*pitch).is_empty())
        })
        .collect();
    if pitches.is_empty() {
        return Err("The selected register has no playable pitches on this string layout".into());
    }
    let mut warnings = Vec::new();
    if !protected.is_empty() {
        warnings.push(format!("{} locked MIDI passage(s), including their rests, are copied unchanged within this window. Whole clip locks are supported; individual MIDI note locks are not available.", protected.len()));
    }
    if protected
        .iter()
        .flat_map(|span| &span.notes)
        .any(|note| note.pitch < settings.low_note || note.pitch > settings.high_note)
    {
        warnings.push(
            "Some locked notes lie outside the requested register; their pitches are preserved"
                .into(),
        );
    }
    if let Some(reference) = &reference {
        if reference.confidence < 0.6 {
            warnings.push("Humming pitch periodicity is weak. Review and correct the interpreted notes in Ideas before applying bass".into());
        }
        if reference.start > EPS || reference.end < settings.length_beats - EPS {
            warnings.push("The humming source covers only part of this range. It is aligned at its existing song position; no phrase repetition or time stretching is invented".into());
        }
    }
    let p = profile(settings.genre);
    let intent = section_intent(project, &settings);
    let activity = (settings.activity
        * intent.map_or(1.0, |(activity, energy)| {
            (0.5 + activity) * (0.75 + energy * 0.5)
        }))
    .clamp(0.0, 1.0);
    let energy_gain = intent.map_or(1.0, |(_, energy)| 0.8 + energy * 0.4);
    let bar = f64::from(project.time_signature[0]) * 4.0 / f64::from(project.time_signature[1]);
    let mut candidates = Vec::new();
    for index in 0..3 {
        cancelled(cancel)?;
        let mut rng = Rng(settings.seed ^ (index as u64 + 1).wrapping_mul(0xD1B54A32D192ED03));
        let mut notes: Vec<Note> = protected
            .iter()
            .flat_map(|span| span.notes.clone())
            .collect();
        let mut generated = Vec::<Note>::new();
        let mut previous = None;
        let density = (p.density * (0.25 + activity * 1.65) * [0.65, 1.0, 1.15][index]).min(0.98);
        let color = (settings.color * [0.5, 1.0, 1.4][index]).min(1.0);
        for (span_index, span) in spans.iter().enumerate() {
            let mut tick = 0usize;
            loop {
                cancelled(cancel)?;
                let beat = if tick == 0 {
                    span.start
                } else {
                    ((span.start / p.step).floor() + tick as f64) * p.step
                };
                if beat >= span.end - EPS {
                    break;
                }
                tick += 1;
                if let Some(lock) = protected
                    .iter()
                    .find(|lock| lock.start <= beat && beat < lock.end)
                {
                    previous = lock
                        .notes
                        .iter()
                        .rfind(|note| {
                            settings.start_beat + note.start_beat <= beat + EPS
                                && note.velocity > 0.0
                        })
                        .map(|note| note.pitch)
                        .or(previous);
                    continue;
                }
                // A short locked clip may fall between grid ticks. Its final sounding
                // pitch still constrains the next generated transition.
                if let Some(locked_note) = protected
                    .iter()
                    .flat_map(|lock| &lock.notes)
                    .filter(|note| {
                        note.velocity > 0.0 && settings.start_beat + note.start_beat <= beat + EPS
                    })
                    .max_by(|a, b| a.start_beat.total_cmp(&b.start_beat))
                    && generated
                        .last()
                        .is_none_or(|last| last.start_beat < locked_note.start_beat)
                {
                    previous = Some(locked_note.pitch);
                }
                let first = tick == 1;
                let bar_phase = beat.rem_euclid(bar);
                let downbeat = bar_phase < EPS || bar - bar_phase < EPS;
                let strong = first || downbeat;
                let offbeat =
                    (beat * 2.0).round() as i64 % 2 != 0 || (beat - beat.round()).abs() > EPS;
                let phrase_end = bar_phase >= (bar - 1.0).max(0.0);
                let djent_accent = ((bar_phase * 4.0).round() as usize % 16).is_multiple_of(3);
                let probability = density
                    + if offbeat {
                        settings.syncopation * 0.28 - 0.14
                    } else {
                        0.12
                    }
                    + if phrase_end {
                        settings.fill * 0.40
                    } else {
                        0.0
                    }
                    + if settings.genre == HarmonyGenre::Djent && djent_accent {
                        0.20
                    } else {
                        0.0
                    };
                if !strong && rng.unit() > probability.clamp(0.02, 0.99) {
                    continue;
                }
                let mut pitch = nearest(span.chord.root, previous, &settings, layout.as_ref());
                if !strong && rng.unit() < color * (1.0 - p.root + 0.40) {
                    let intervals = span.chord.quality.intervals();
                    let choice = 1 + rng.next() as usize % (intervals.len() - 1);
                    let pc = (span.chord.root + intervals[choice] % 12) % 12;
                    pitch = nearest(pc, previous, &settings, layout.as_ref()).or(pitch);
                }
                // Scalar passing motion is restricted to weak phrase-end ticks. The
                // selected chord's third defines the local major/minor step pattern.
                if !strong
                    && phrase_end
                    && rng.unit() < color * settings.fill * 0.5
                    && let Some(prev) = previous
                {
                    let minor = span.chord.quality.intervals().contains(&3);
                    let scale: &[u8] = if minor {
                        &[0, 2, 3, 5, 7, 8, 10]
                    } else {
                        &[0, 2, 4, 5, 7, 9, 11]
                    };
                    let choices: Vec<_> = pitches
                        .iter()
                        .copied()
                        .filter(|pitch| {
                            (1..=2).contains(&prev.abs_diff(*pitch))
                                && prev.abs_diff(*pitch) <= settings.max_leap
                                && scale.contains(&((pitch + 12 - span.chord.root) % 12))
                        })
                        .collect();
                    if !choices.is_empty() {
                        pitch = Some(choices[rng.next() as usize % choices.len()]);
                    }
                }
                // A chromatic pickup has an explicit destination: the following chord root.
                if !strong
                    && span.end - beat <= p.step + EPS
                    && span_index + 1 < spans.len()
                    && rng.unit() < settings.fill * color
                {
                    let next_root = spans[span_index + 1].chord.root;
                    if let Some(destination) =
                        nearest(next_root, previous, &settings, layout.as_ref())
                    {
                        let direction = if rng.unit() < 0.5 { -1i16 } else { 1 };
                        let approach = i16::from(destination) + direction;
                        if approach >= i16::from(settings.low_note)
                            && approach <= i16::from(settings.high_note)
                        {
                            let approach = approach as u8;
                            if previous
                                .is_none_or(|prev| prev.abs_diff(approach) <= settings.max_leap)
                                && layout.as_ref().is_none_or(|layout| {
                                    !layout.positions_for_pitch(approach).is_empty()
                                })
                            {
                                pitch = Some(approach);
                            }
                        }
                    }
                }
                let Some(pitch) = pitch else {
                    return Err(format!(
                        "Cannot reach {} within the chosen register and {}-semitone leap limit. Widen the register or maximum leap",
                        crate::harmony::pitch_class_name(span.chord.root),
                        settings.max_leap
                    ));
                };
                let shifted = beat
                    + if offbeat && !strong {
                        f64::from(settings.groove) * p.step * 0.28
                    } else {
                        0.0
                    };
                if protected
                    .iter()
                    .any(|span| span.start <= shifted && shifted < span.end)
                {
                    continue;
                }
                let next_lock = protected
                    .iter()
                    .filter(|lock| lock.start > shifted)
                    .map(|lock| lock.start)
                    .min_by(f64::total_cmp)
                    .unwrap_or(span.end);
                let sustain = if phrase_end && settings.fill > 0.5 {
                    p.step
                } else {
                    p.sustain * (1.30 - f64::from(activity) * 0.80)
                };
                let length = (sustain * p.gate)
                    .min(span.end - shifted)
                    .min(next_lock - shifted);
                if length <= EPS {
                    continue;
                }
                if let Some(last) = generated.last_mut()
                    && last.start_beat + last.length_beats > shifted - settings.start_beat
                {
                    last.length_beats = shifted - settings.start_beat - last.start_beat;
                }
                generated.push(Note {
                    pitch,
                    start_beat: shifted - settings.start_beat,
                    length_beats: length,
                    velocity: ((if strong { 0.92 } else { 0.70 }) * energy_gain
                        + (rng.unit() - 0.5) * settings.groove * 0.12)
                        .clamp(0.35, 0.98),
                    string_position: layout
                        .as_ref()
                        .and_then(|layout| layout.positions_for_pitch(pitch).first().copied()),
                });
                previous = Some(pitch);
                if notes.len() + generated.len() > MAX_NOTES {
                    return Err(
                        "Bass exceeds 8192 notes. Shorten the window or reduce activity".into(),
                    );
                }
            }
        }
        notes.extend(generated);
        notes.sort_by(|a, b| a.start_beat.total_cmp(&b.start_beat));
        notes.retain(|note| note.length_beats > 0.0);
        let playability = motion_metric(&notes, settings.max_leap);
        if playability < 1.0 {
            warnings.push("Locked bass transitions exceed the selected leap limit; original locked music is preserved".into());
        }
        candidates.push(BassCandidate { name: ["Root foundation", "Pocket & pulse", "Melodic connection"][index].into(), notes, playability,
            explanations: vec![p.description.into(), "Chord and bar entrances anchor the actual root. Weak beats use chord tones; phrase-end chromatic pickups approach the next root.".into(),
                format!("{} · MIDI {}–{} · maximum generated leap {} semitones · seed {}", settings.genre.name(), settings.low_note, settings.high_note, settings.max_leap, settings.seed)] });
    }
    if let Some(reference) = &reference {
        for (index, candidate) in candidates.iter_mut().enumerate() {
            warnings.extend(refine_reference(
                candidate,
                reference,
                &settings,
                &spans,
                &protected,
                layout.as_ref(),
                index,
                cancel,
            )?);
        }
    }
    if let Some((bass_activity, energy)) = intent {
        for candidate in &mut candidates {
            candidate.explanations.push(format!("Section bass activity {:.0}% and energy {:.0}% shape density, sustain and velocity.", bass_activity * 100.0, energy * 100.0));
        }
    }
    warnings.sort();
    warnings.dedup();
    Ok(BassPreview {
        signature: input_signature(project, &settings),
        settings,
        candidates,
        warnings,
    })
}

fn check_candidate<'a>(
    project: &Project,
    preview: &'a BassPreview,
    index: usize,
) -> Result<&'a BassCandidate, String> {
    project.validate()?;
    preview.settings.validate()?;
    if input_signature(project, &preview.settings) != preview.signature {
        return Err("Harmony, humming evidence, bass settings or locked passages changed. Generate bass again before applying or previewing".into());
    }
    let candidate = preview
        .candidates
        .get(index)
        .ok_or("Choose an available bass alternative")?;
    if candidate.notes.len() > MAX_NOTES {
        return Err("Bass alternative exceeds 8192 notes".into());
    }
    let protected = protected_spans(project, &preview.settings)?;
    for span in &protected {
        let actual: Vec<_> = candidate
            .notes
            .iter()
            .filter(|note| {
                preview.settings.start_beat + note.start_beat < span.end
                    && preview.settings.start_beat + note.start_beat + note.length_beats
                        > span.start
            })
            .cloned()
            .collect();
        if actual != span.notes {
            return Err(
                "A locked bass passage was changed in this alternative. Generate again".into(),
            );
        }
    }
    if let Some(reference) = humming_reference(project, &preview.settings)? {
        reference_locks_match(&reference, &candidate.notes)?;
    }
    let layout = layout(project, preview.settings.target);
    let mut last_end = 0.0;
    let mut previous: Option<u8> = None;
    for note in &candidate.notes {
        if note.pitch > 127
            || !note.start_beat.is_finite()
            || !note.length_beats.is_finite()
            || note.start_beat < 0.0
            || note.length_beats <= 0.0
            || note.start_beat + note.length_beats > preview.settings.length_beats + EPS
            || !note.velocity.is_finite()
            || !(0.0..=1.0).contains(&note.velocity)
        {
            return Err("Bass alternative contains an invalid MIDI note".into());
        }
        if note.velocity > 0.0 {
            if note.start_beat < last_end - EPS {
                return Err("Bass alternative must be monophonic".into());
            }
            last_end = note.start_beat + note.length_beats;
            let is_locked = protected.iter().any(|span| span.notes.contains(note));
            if !is_locked
                && (note.pitch < preview.settings.low_note
                    || note.pitch > preview.settings.high_note
                    || layout
                        .as_ref()
                        .is_some_and(|layout| layout.positions_for_pitch(note.pitch).is_empty())
                    || previous.is_some_and(|pitch| {
                        pitch.abs_diff(note.pitch) > preview.settings.max_leap
                    }))
            {
                return Err(
                    "Generated bass exceeds its register, string layout or maximum leap".into(),
                );
            }
            previous = Some(note.pitch);
        }
    }
    Ok(candidate)
}
fn bass_track(
    project: &Project,
    preview: &BassPreview,
    candidate: &BassCandidate,
    instrument: Option<Uuid>,
) -> Result<Track, String> {
    let mut track = Track::new(TrackKind::Midi);
    track.name = format!("Bass · {}", candidate.name);
    track.role = Some("Bass".into());
    track.generated_part = Some(crate::export::GeneratedPartKind::Bass);
    if let Some(id) = instrument {
        let source = project
            .find_track(id)
            .filter(|track| track.kind == TrackKind::Midi && track.has_pitched_instrument())
            .ok_or("Choose an existing MIDI track with a loaded bass instrument")?;
        track.plugin = source.plugin.clone();
        track.native_instrument = source.native_instrument.clone();
        track.string_layout = layout(project, Some(id));
    } else {
        track.string_layout = layout(project, preview.settings.target);
    }
    let protected = protected_spans(project, &preview.settings)?;
    let start = preview.settings.start_beat;
    let end = start + preview.settings.length_beats;
    let mut cursor = start;
    for span in &protected {
        if span.start > cursor + EPS {
            track
                .clips
                .push(window_clip(candidate, start, cursor, span.start));
        }
        let notes = span
            .notes
            .iter()
            .map(|note| {
                let mut note = note.clone();
                note.start_beat -= span.start - start;
                note
            })
            .collect();
        let mut clip = Clip::midi(
            format!("Locked · {}", span.name),
            span.start,
            span.end - span.start,
            notes,
        );
        clip.locked = true;
        clip.source_clip = Some(span.source);
        track.clips.push(clip);
        cursor = span.end;
    }
    if cursor < end - EPS {
        track.clips.push(window_clip(candidate, start, cursor, end));
    }
    if let Some(source) = preview.settings.reference_source {
        for clip in &mut track.clips {
            if !clip.locked {
                clip.source_clip = Some(source);
            }
        }
    }
    Ok(track)
}
fn window_clip(candidate: &BassCandidate, origin: f64, start: f64, end: f64) -> Clip {
    let notes = candidate
        .notes
        .iter()
        .filter(|note| {
            origin + note.start_beat >= start - EPS && origin + note.start_beat < end - EPS
        })
        .map(|note| {
            let mut note = note.clone();
            note.start_beat -= start - origin;
            note
        })
        .collect();
    Clip::midi(&candidate.name, start, end - start, notes)
}
/// Creates one editable MIDI alternative. Old sources and the harmony lane are untouched.
pub fn apply_candidate(
    project: &Project,
    preview: &BassPreview,
    index: usize,
    instrument: Option<Uuid>,
) -> Result<(Project, Uuid), String> {
    let candidate = check_candidate(project, preview, index)?;
    let track = bass_track(project, preview, candidate, instrument)?;
    let id = track.id;
    let mut next = project.clone();
    next.bass_generation = preview.settings.clone();
    next.tracks.push(track);
    next.validate()?;
    Ok((next, id))
}
/// Retains track identities and complete VST state for live-instance audition reuse.
pub fn preview_project(
    project: &Project,
    preview: &BassPreview,
    index: usize,
    instrument: Option<Uuid>,
) -> Result<Project, String> {
    let candidate = check_candidate(project, preview, index)?;
    let instrument =
        instrument.ok_or("Load and choose a VST3 instrument on a MIDI track to listen to bass")?;
    let track = bass_track(project, preview, candidate, Some(instrument))?;
    let mut isolated = project.clone();
    crate::routing::isolate_audition(&mut isolated, instrument);
    for original in &mut isolated.tracks {
        original.solo = false;
        original.armed = false;
        original.monitor = false;
        original.muted = original.id != instrument;
        if original.id == instrument {
            original.clips = track.clips.clone();
            original.render_cache = None;
            original.idea_preview_owner = None;
        }
    }
    isolated.bass_generation = preview.settings.clone();
    // Source-linked ideas stay valid on their original tracks; no metadata needs removal.
    isolated.loop_region = Some([
        preview.settings.start_beat,
        preview.settings.start_beat + preview.settings.length_beats,
    ]);
    isolated.validate()?;
    Ok(isolated)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{HarmonyEvent, PluginRef, SongSection};
    fn chord(name: &str, start: f64, length: f64) -> HarmonyEvent {
        HarmonyEvent {
            id: Uuid::new_v4(),
            name: name.into(),
            start_beat: start,
            length_beats: length,
            locked: false,
            chord: None,
        }
    }
    fn fixture() -> Project {
        let mut project = Project::new();
        project.harmony = vec![
            chord("Em7", 0.0, 4.0),
            chord("Cmaj7", 4.0, 4.0),
            chord("G", 8.0, 4.0),
            chord("D7", 12.0, 4.0),
        ];
        project
    }
    fn note(pitch: u8, start: f64, length: f64) -> Note {
        Note {
            pitch,
            start_beat: start,
            length_beats: length,
            velocity: 0.8,
            string_position: None,
        }
    }
    fn instrument(project: &mut Project) -> Uuid {
        let id = project.add_track(TrackKind::Midi);
        project.find_track_mut(id).unwrap().plugin = Some(PluginRef {
            path: "bass.vst3".into(),
            class_id: crate::strings::NOCTAVE_BASS_CLASS.into(),
            name: "Bass".into(),
            state: vec![1, 3, 7],
            parameters: [(1, 0.7)].into_iter().collect(),
        });
        id
    }
    fn music(preview: &BassPreview) -> Vec<Vec<Note>> {
        preview
            .candidates
            .iter()
            .map(|candidate| candidate.notes.clone())
            .collect()
    }
    fn humming(project: &mut Project, start: f64, length: f64, notes: Vec<Note>) -> Uuid {
        let mut track = Track::new(TrackKind::Idea);
        track.role = Some("Humming melody".into());
        let clip = Clip {
            id: Uuid::new_v4(),
            name: "Hummed bass contour".into(),
            start_beat: start,
            length_beats: length,
            source_offset_beats: 0.0,
            locked: false,
            source_clip: None,
            audio_edit: Default::default(),
            warp_source: None,
            midi_controls: Vec::new(),
            content: ClipContent::Audio {
                path: "humming-reference.wav".into(),
                peaks: vec![0.4],
                source_duration_seconds: length * 0.5,
            },
        };
        let id = clip.id;
        let signature = crate::ideas::source_signature(project, &clip, "Humming melody");
        track.clips.push(clip);
        project.tracks.push(track);
        project.ensure_raw_idea(id).analysis = Some(crate::ideas::IdeaAnalysis {
            signature,
            detector_version: crate::ideas::DETECTOR_VERSION,
            source_length_beats: length,
            role: "Humming melody".into(),
            raw_notes: notes.clone(),
            notes: notes.clone(),
            observations: notes
                .iter()
                .map(|note| crate::ideas::PitchObservation {
                    frequency_hz: (440.0 * 2.0_f64.powf((f64::from(note.pitch) - 69.0) / 12.0))
                        as f32,
                    confidence: 0.95,
                })
                .collect(),
            phrases: vec![crate::ideas::PhraseRange {
                start_beat: 0.0,
                end_beat: length,
            }],
            confidence: 0.95,
            warnings: vec![],
        });
        id
    }
    fn humming_fixture() -> (Project, BassSettings, Uuid) {
        let mut project = fixture();
        project.harmony = vec![chord("Em7", 0.0, 16.0)];
        let source = humming(
            &mut project,
            0.0,
            16.0,
            vec![note(64, 0.35, 0.8), note(67, 2.15, 0.5), note(71, 4.6, 0.9)],
        );
        let settings = BassSettings {
            reference_source: Some(source),
            reference_strength: 1.0,
            ..Default::default()
        };
        (project, settings, source)
    }
    #[test]
    fn exact_humming_retains_source_onsets_sustains_rests_and_contour_without_mutation() {
        let (project, settings, source) = humming_fixture();
        let before = serde_json::to_value(&project).unwrap();
        let interpreted = &project
            .raw_idea(source)
            .unwrap()
            .analysis
            .as_ref()
            .unwrap()
            .notes;
        let preview = generate(&project, &settings).unwrap();
        for candidate in &preview.candidates {
            assert_eq!(candidate.notes.len(), interpreted.len());
            for (actual, reference) in candidate.notes.iter().zip(interpreted) {
                assert_eq!(actual.start_beat, reference.start_beat);
                assert_eq!(actual.length_beats, reference.length_beats);
                assert_eq!(actual.pitch % 12, reference.pitch % 12);
                assert!((settings.low_note..=settings.high_note).contains(&actual.pitch));
            }
            for (actual, original) in candidate.notes.windows(2).zip(interpreted.windows(2)) {
                assert_eq!(
                    i16::from(actual[1].pitch) - i16::from(actual[0].pitch),
                    i16::from(original[1].pitch) - i16::from(original[0].pitch)
                );
            }
        }
        let (next, id) = apply_candidate(&project, &preview, 0, None).unwrap();
        assert_eq!(
            next.find_track(id).unwrap().clips[0].source_clip,
            Some(source)
        );
        assert_eq!(serde_json::to_value(&project).unwrap(), before);
    }
    #[test]
    fn humming_strength_changes_real_rhythm_and_seeded_alternatives() {
        let (project, settings, _) = humming_fixture();
        let exact = generate(&project, &settings).unwrap();
        let loose_settings = BassSettings {
            reference_strength: 0.25,
            ..settings.clone()
        };
        let loose = generate(&project, &loose_settings).unwrap();
        assert_ne!(music(&exact), music(&loose));
        assert_eq!(
            music(&loose),
            music(&generate(&project, &loose_settings).unwrap())
        );
        assert_ne!(
            music(&loose),
            music(
                &generate(
                    &project,
                    &BassSettings {
                        seed: loose_settings.seed + 1,
                        ..loose_settings
                    }
                )
                .unwrap()
            )
        );
        assert_ne!(loose.candidates[0].notes, loose.candidates[1].notes);
        for index in 0..3 {
            apply_candidate(&project, &loose, index, None).unwrap();
        }
    }
    #[test]
    fn reference_is_aligned_and_cropped_without_reapplying_audio_offsets_or_tempo() {
        let (mut project, _, source) = humming_fixture();
        project.tempo_map = vec![
            crate::tempo::TempoPoint::new(4.0, 60.0, crate::tempo::TempoCurve::Step),
            crate::tempo::TempoPoint::new(8.0, 180.0, crate::tempo::TempoCurve::Step),
        ];
        let clip = project.find_clip_mut(source).unwrap();
        clip.start_beat = 4.0;
        clip.source_offset_beats = 3.0;
        let signature = crate::ideas::source_signature(
            &project,
            project.find_clip(source).unwrap(),
            "Humming melody",
        );
        project
            .raw_idea_mut(source)
            .unwrap()
            .analysis
            .as_mut()
            .unwrap()
            .signature = signature;
        let section = SongSection::new("Exact source window", 5.0, 4.0);
        let section_id = section.id;
        project.sections.push(section);
        let settings = BassSettings {
            section: Some(section_id),
            reference_source: Some(source),
            reference_strength: 1.0,
            ..Default::default()
        };
        let aligned = reference_preview(&project, &settings).unwrap();
        assert_eq!(aligned[0].start_beat, 0.0);
        assert!((aligned[0].length_beats - 0.15).abs() < EPS);
        assert!((aligned[1].start_beat - 1.15).abs() < EPS);
        assert!((aligned[2].start_beat - 3.6).abs() < EPS);
        assert!((aligned[2].length_beats - 0.4).abs() < EPS);
        let preview = generate(&project, &settings).unwrap();
        for candidate in &preview.candidates {
            assert_eq!(candidate.notes.len(), aligned.len());
            for (note, reference) in candidate.notes.iter().zip(&aligned) {
                assert_eq!(note.start_beat, reference.start_beat);
                assert_eq!(note.length_beats, reference.length_beats);
            }
        }
    }
    #[test]
    fn corrections_and_locks_invalidate_humming_previews_and_are_hard_constraints() {
        let (mut project, mut settings, source) = humming_fixture();
        let old = generate(&project, &settings).unwrap();
        let idea = project.raw_idea_mut(source).unwrap();
        let mut corrected = idea.analysis.as_ref().unwrap().notes[0].clone();
        corrected.pitch = 67;
        corrected.velocity = 0.61;
        idea.correct_note(0, corrected.clone()).unwrap();
        idea.settings.locked_notes = vec![0];
        assert_ne!(old.signature, input_signature(&project, &settings));
        assert!(apply_candidate(&project, &old, 0, None).is_err());
        settings.reference_strength = 0.1;
        settings.high_note = 84;
        settings.max_leap = 24;
        let preview = generate(&project, &settings).unwrap();
        for candidate in &preview.candidates {
            assert!(candidate.notes.contains(&corrected));
        }
        let mut forged = preview.clone();
        forged.candidates[0]
            .notes
            .iter_mut()
            .find(|note| note.start_beat == corrected.start_beat)
            .unwrap()
            .pitch = 64;
        assert!(
            apply_candidate(&project, &forged, 0, None)
                .unwrap_err()
                .contains("locked humming")
        );
        settings.high_note = 55;
        assert!(
            generate(&project, &settings)
                .unwrap_err()
                .contains("locked humming pitch")
        );
    }
    #[test]
    fn locked_humming_rhythm_keeps_phrase_rests_and_reports_harmony_conflicts() {
        let (mut project, mut settings, source) = humming_fixture();
        project.raw_idea_mut(source).unwrap().settings.lock_rhythm = true;
        settings.reference_strength = 0.0;
        let preview = generate(&project, &settings).unwrap();
        for candidate in &preview.candidates {
            assert_eq!(candidate.notes.len(), 3);
        }
        project.raw_idea_mut(source).unwrap().settings.lock_pitch = true;
        settings.high_note = 84;
        settings.max_leap = 24;
        project.harmony[0].name = "C".into();
        assert!(
            generate(&project, &settings)
                .unwrap_err()
                .contains("conflicts with")
        );
    }
    #[test]
    fn sustained_humming_fits_every_crossed_chord_and_never_shortens_a_hard_lock() {
        let mut project = fixture();
        project.harmony = vec![chord("C", 0.0, 4.0), chord("Em", 4.0, 12.0)];
        let source = humming(&mut project, 0.0, 16.0, vec![note(64, 3.0, 2.0)]);
        let settings = BassSettings {
            reference_source: Some(source),
            reference_strength: 1.0,
            ..Default::default()
        };
        let preview = generate(&project, &settings).unwrap();
        for candidate in &preview.candidates {
            assert_eq!(candidate.notes.len(), 1);
            assert_eq!(candidate.notes[0].length_beats, 2.0);
            assert!([4, 7].contains(&(candidate.notes[0].pitch % 12)));
        }
        project.raw_idea_mut(source).unwrap().settings.locked_notes = vec![0];
        project.harmony[1].name = "F#".into();
        let error = generate(&project, &settings).unwrap_err();
        assert!(error.contains("Locked humming pitch"));
        assert!(error.contains("F#"));
        assert_eq!(
            project
                .raw_idea(source)
                .unwrap()
                .analysis
                .as_ref()
                .unwrap()
                .notes[0]
                .length_beats,
            2.0
        );
    }
    #[test]
    fn missing_stale_unpitched_and_outside_humming_are_rejected_with_review_guidance() {
        let (mut project, settings, source) = humming_fixture();
        project.find_clip_mut(source).unwrap().source_offset_beats += 1.0;
        assert!(
            generate(&project, &settings)
                .unwrap_err()
                .contains("stale pitch")
        );
        let (mut project, settings, source) = humming_fixture();
        let track = project
            .tracks
            .iter_mut()
            .find(|track| track.clips.iter().any(|clip| clip.id == source))
            .unwrap();
        track.role = Some("Drums / beatbox".into());
        assert!(
            generate(&project, &settings)
                .unwrap_err()
                .contains("unpitched")
        );
        let (mut project, settings, source) = humming_fixture();
        project.raw_idea_mut(source).unwrap().analysis = None;
        assert!(
            generate(&project, &settings)
                .unwrap_err()
                .contains("Analyze")
        );
        let (project, settings, _) = humming_fixture();
        assert!(
            generate(
                &project,
                &BassSettings {
                    reference_source: Some(Uuid::new_v4()),
                    ..settings.clone()
                }
            )
            .unwrap_err()
            .contains("no longer exists")
        );
        assert!(
            reference_preview(
                &project,
                &BassSettings {
                    start_beat: 20.0,
                    length_beats: 4.0,
                    ..settings
                }
            )
            .unwrap_err()
            .contains("does not overlap")
        );
    }
    #[test]
    fn actual_pitch_detector_evidence_feeds_a_seeded_humming_bass_without_fabrication() {
        let rate = 8_000;
        let mut samples = Vec::new();
        for &(pitch, seconds) in &[
            (Some(64_u8), 0.5),
            (None, 0.2),
            (Some(67), 0.5),
            (None, 0.15),
            (Some(71), 0.5),
        ] {
            let frequency =
                pitch.map(|pitch| 440.0 * 2.0_f64.powf((f64::from(pitch) - 69.0) / 12.0));
            for i in 0..(seconds * f64::from(rate)) as usize {
                let value = frequency.map_or(0.0, |frequency| {
                    (std::f64::consts::TAU * frequency * i as f64 / f64::from(rate)).sin() as f32
                        * 0.4
                });
                samples.push([value, value]);
            }
        }
        let wave = crate::model::WaveData {
            sample_rate: rate,
            samples,
        };
        let analysis = crate::analysis::analyze_reference_with_cancel(
            &wave,
            120.0,
            "Humming melody",
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(
            analysis
                .notes
                .iter()
                .map(|note| note.pitch)
                .collect::<Vec<_>>(),
            vec![64, 67, 71]
        );
        let mut project = fixture();
        project.harmony = vec![chord("Em7", 0.0, 16.0)];
        let source = humming(&mut project, 2.0, 4.0, analysis.notes.clone());
        let saved = project
            .raw_idea_mut(source)
            .unwrap()
            .analysis
            .as_mut()
            .unwrap();
        saved.observations = analysis.observations;
        saved.phrases = analysis.phrases;
        saved.confidence = analysis.confidence;
        let settings = BassSettings {
            start_beat: 2.0,
            length_beats: 4.0,
            reference_source: Some(source),
            reference_strength: 1.0,
            ..Default::default()
        };
        let preview = generate(&project, &settings).unwrap();
        for candidate in &preview.candidates {
            for (note, detected) in candidate.notes.iter().zip(&analysis.notes) {
                assert!((note.start_beat - detected.start_beat).abs() < EPS);
                assert!((note.length_beats - detected.length_beats).abs() < EPS);
                assert_eq!(note.pitch % 12, detected.pitch % 12);
            }
        }
    }
    #[test]
    fn legacy_bass_settings_have_no_reference_and_saved_reference_round_trips() {
        let legacy: BassSettings = serde_json::from_str("{\"seed\":42}").unwrap();
        assert_eq!(legacy.reference_source, None);
        assert_eq!(legacy.reference_strength, 0.75);
        let (_, settings, _) = humming_fixture();
        assert_eq!(
            serde_json::from_slice::<BassSettings>(&serde_json::to_vec(&settings).unwrap())
                .unwrap(),
            settings
        );
        assert!(
            BassSettings {
                reference_strength: f32::NAN,
                ..settings
            }
            .validate()
            .is_err()
        );
    }
    #[test]
    fn deterministic_seed_and_three_distinct_playable_monophonic_alternatives() {
        let project = fixture();
        let settings = BassSettings::default();
        let preview = generate(&project, &settings).unwrap();
        assert_eq!(
            music(&preview),
            music(&generate(&project, &settings).unwrap())
        );
        assert_eq!(preview.candidates.len(), 3);
        assert_ne!(preview.candidates[0].notes, preview.candidates[1].notes);
        assert_ne!(
            music(&preview),
            music(
                &generate(
                    &project,
                    &BassSettings {
                        seed: settings.seed + 1,
                        ..settings.clone()
                    }
                )
                .unwrap()
            )
        );
        for candidate in &preview.candidates {
            assert!(!candidate.notes.is_empty());
            assert_eq!(candidate.playability, 1.0);
            for note in &candidate.notes {
                assert!((settings.low_note..=settings.high_note).contains(&note.pitch));
            }
            for pair in candidate.notes.windows(2) {
                assert!(pair[0].start_beat + pair[0].length_beats <= pair[1].start_beat + EPS);
                assert!(pair[0].pitch.abs_diff(pair[1].pitch) <= settings.max_leap);
            }
        }
    }
    #[test]
    fn strong_chord_entrances_follow_real_root_instead_of_invented_harmony() {
        let project = fixture();
        let preview = generate(&project, &BassSettings::default()).unwrap();
        for candidate in &preview.candidates {
            for event in &project.harmony {
                let note = candidate
                    .notes
                    .iter()
                    .find(|note| (note.start_beat - event.start_beat).abs() < EPS)
                    .unwrap();
                assert_eq!(note.pitch % 12, parse_chord(&event.name).unwrap().root);
            }
        }
        let mut partial = fixture();
        partial.harmony = vec![chord("C", 0.0, 6.3), chord("D", 6.3, 9.7)];
        let preview = generate(
            &partial,
            &BassSettings {
                start_beat: 0.3,
                length_beats: 8.0,
                ..Default::default()
            },
        )
        .unwrap();
        for candidate in &preview.candidates {
            let bar = candidate
                .notes
                .iter()
                .find(|note| (note.start_beat + 0.3 - 4.0).abs() < EPS)
                .unwrap();
            assert_eq!(bar.pitch % 12, 0);
        }
    }
    #[test]
    fn genre_controls_change_actual_rhythm_and_articulation() {
        let project = fixture();
        let settings = BassSettings::default();
        let results: Vec<_> = HarmonyGenre::ALL
            .iter()
            .map(|genre| {
                music(
                    &generate(
                        &project,
                        &BassSettings {
                            genre: *genre,
                            ..settings.clone()
                        },
                    )
                    .unwrap(),
                )
            })
            .collect();
        for a in 0..results.len() {
            for b in a + 1..results.len() {
                assert_ne!(results[a], results[b]);
            }
        }
        for changed in [
            BassSettings {
                activity: 1.0,
                ..settings.clone()
            },
            BassSettings {
                color: 1.0,
                ..settings.clone()
            },
            BassSettings {
                groove: 1.0,
                ..settings.clone()
            },
            BassSettings {
                syncopation: 1.0,
                ..settings.clone()
            },
            BassSettings {
                fill: 1.0,
                ..settings.clone()
            },
        ] {
            assert_ne!(
                music(&generate(&project, &settings).unwrap()),
                music(&generate(&project, &changed).unwrap())
            );
        }
    }
    #[test]
    fn zero_color_keeps_all_alternatives_on_current_chord_roots() {
        let project = fixture();
        let settings = BassSettings {
            color: 0.0,
            activity: 1.0,
            fill: 1.0,
            ..Default::default()
        };
        let preview = generate(&project, &settings).unwrap();
        for note in preview
            .candidates
            .iter()
            .flat_map(|candidate| &candidate.notes)
        {
            let event = project
                .harmony
                .iter()
                .find(|event| {
                    event.start_beat <= note.start_beat
                        && note.start_beat < event.start_beat + event.length_beats
                })
                .unwrap();
            assert_eq!(note.pitch % 12, parse_chord(&event.name).unwrap().root);
        }
    }
    #[test]
    fn chromatic_approaches_resolve_to_next_chord_on_weak_beats() {
        let project = fixture();
        let settings = BassSettings {
            genre: HarmonyGenre::JRock,
            color: 1.0,
            activity: 1.0,
            fill: 1.0,
            ..Default::default()
        };
        let mut found = false;
        for seed in 0..12 {
            let preview = generate(
                &project,
                &BassSettings {
                    seed,
                    ..settings.clone()
                },
            )
            .unwrap();
            for candidate in preview.candidates {
                for event in project.harmony.iter().skip(1) {
                    let next = candidate
                        .notes
                        .iter()
                        .position(|note| (note.start_beat - event.start_beat).abs() < EPS)
                        .unwrap();
                    if next > 0 {
                        let before = &candidate.notes[next - 1];
                        let current = &candidate.notes[next];
                        if current.start_beat - before.start_beat <= 0.32
                            && current.pitch.abs_diff(before.pitch) == 1
                        {
                            found = true;
                        }
                    }
                }
            }
        }
        assert!(
            found,
            "High-color fills must produce actual chromatic root pickups"
        );
    }
    #[test]
    fn harmony_gaps_unknown_labels_and_overlaps_fail_with_actionable_errors() {
        let mut project = fixture();
        project.harmony[1].start_beat = 4.5;
        project.harmony[1].length_beats = 3.5;
        assert!(
            generate(&project, &BassSettings::default())
                .unwrap_err()
                .contains("gap")
        );
        project = fixture();
        project.harmony[1].name = "mysterious pad".into();
        assert!(
            generate(&project, &BassSettings::default())
                .unwrap_err()
                .contains("supported harmony")
        );
        project = fixture();
        project.harmony[1].start_beat = 3.5;
        assert!(
            generate(&project, &BassSettings::default())
                .unwrap_err()
                .contains("overlapping")
        );
    }
    #[test]
    fn partial_windows_and_section_context_stay_local_and_complete() {
        let mut project = fixture();
        let section = SongSection {
            id: Uuid::new_v4(),
            name: "Verse".into(),
            start_beat: 2.5,
            length_beats: 6.0,
            locked: false,
            design: Default::default(),
        };
        let id = section.id;
        project.sections.push(section);
        let settings = BassSettings {
            section: Some(id),
            ..Default::default()
        };
        let preview = generate(&project, &settings).unwrap();
        assert_eq!(preview.settings.start_beat, 2.5);
        assert_eq!(preview.settings.length_beats, 6.0);
        assert_eq!(preview.signature, input_signature(&project, &settings));
        for candidate in &preview.candidates {
            assert_eq!(candidate.notes.first().unwrap().start_beat, 0.0);
            assert!(
                candidate
                    .notes
                    .iter()
                    .all(|n| n.start_beat + n.length_beats <= 6.0 + EPS)
            );
        }
    }
    #[test]
    fn locked_notes_and_rests_are_preserved_with_trimmed_source_offsets() {
        let mut project = fixture();
        let target = instrument(&mut project);
        let mut clip = Clip::midi(
            "Locked",
            3.0,
            3.0,
            vec![note(40, 1.0, 0.5), note(43, 2.0, 0.5)],
        );
        clip.source_offset_beats = 1.0;
        clip.locked = true;
        let source = clip.id;
        project.find_track_mut(target).unwrap().clips.push(clip);
        let before = serde_json::to_value(&project).unwrap();
        let settings = BassSettings {
            start_beat: 2.0,
            length_beats: 8.0,
            target: Some(target),
            ..Default::default()
        };
        let preview = generate(&project, &settings).unwrap();
        for candidate in &preview.candidates {
            let protected: Vec<_> = candidate
                .notes
                .iter()
                .filter(|n| n.start_beat >= 1.0 - EPS && n.start_beat < 4.0 - EPS)
                .cloned()
                .collect();
            assert_eq!(protected, vec![note(40, 1.0, 0.5), note(43, 2.0, 0.5)]);
        }
        let (next, id) = apply_candidate(&project, &preview, 0, Some(target)).unwrap();
        assert_eq!(serde_json::to_value(&project).unwrap(), before);
        assert_eq!(
            serde_json::to_value(&next.tracks[..project.tracks.len()]).unwrap(),
            before["tracks"]
        );
        let new = next.find_track(id).unwrap();
        let copied = new.clips.iter().find(|clip| clip.locked).unwrap();
        assert_eq!(copied.source_clip, Some(source));
        assert_eq!(copied.start_beat, 3.0);
        assert_eq!(copied.length_beats, 3.0);
        let mut altered = preview.clone();
        altered.candidates[0]
            .notes
            .iter_mut()
            .find(|note| note.start_beat == 1.0)
            .unwrap()
            .pitch = 41;
        assert!(apply_candidate(&project, &altered, 0, Some(target)).is_err());
    }
    #[test]
    fn locked_partial_note_preserves_velocity_and_fingering_without_outside_events() {
        let mut project = fixture();
        let target = instrument(&mut project);
        let mut original = note(40, 0.0, 4.0);
        original.velocity = 0.63;
        original.string_position = Some(crate::strings::StringPosition { string: 2, fret: 7 });
        let mut clip = Clip::midi("Held bass", 0.0, 4.0, vec![original.clone()]);
        clip.locked = true;
        project.find_track_mut(target).unwrap().clips.push(clip);
        let preview = generate(
            &project,
            &BassSettings {
                start_beat: 1.0,
                length_beats: 2.0,
                target: Some(target),
                ..Default::default()
            },
        )
        .unwrap();
        original.length_beats = 2.0;
        for candidate in &preview.candidates {
            assert_eq!(candidate.notes, vec![original.clone()]);
        }
        let (next, id) = apply_candidate(&project, &preview, 0, Some(target)).unwrap();
        assert_eq!(
            next.find_track(id).unwrap().clips[0].effective_notes(),
            vec![original]
        );
    }
    #[test]
    fn unsorted_short_locked_passages_stay_preserved_when_groove_crosses_their_start() {
        let mut project = fixture();
        let target = instrument(&mut project);
        let mut clip = Clip::midi(
            "Tiny locked passage",
            0.51,
            0.2,
            vec![note(43, 0.1, 0.1), note(40, 0.0, 0.1)],
        );
        clip.locked = true;
        project.find_track_mut(target).unwrap().clips.push(clip);
        let settings = BassSettings {
            target: Some(target),
            groove: 1.0,
            activity: 1.0,
            syncopation: 1.0,
            genre: HarmonyGenre::JRock,
            ..Default::default()
        };
        let preview = generate(&project, &settings).unwrap();
        for index in 0..3 {
            apply_candidate(&project, &preview, index, Some(target)).unwrap();
        }
    }
    #[test]
    fn valid_tiny_locked_notes_are_not_discarded_by_generator_tolerances() {
        let mut project = fixture();
        let target = instrument(&mut project);
        let mut clip = Clip::midi("Tiny valid note", 0.0, 2.0, vec![note(40, 0.5, 1e-9)]);
        clip.locked = true;
        // The model computes effective playback durations from clipped endpoints.
        // Compare to the source's audible events, including floating-point rounding.
        let original = clip.effective_notes().remove(0);
        project.find_track_mut(target).unwrap().clips.push(clip);
        let preview = generate(
            &project,
            &BassSettings {
                target: Some(target),
                ..Default::default()
            },
        )
        .unwrap();
        for candidate in &preview.candidates {
            assert!(candidate.notes.contains(&original));
        }
        let (next, id) = apply_candidate(&project, &preview, 0, Some(target)).unwrap();
        assert_eq!(
            next.find_track(id)
                .unwrap()
                .clips
                .iter()
                .find(|clip| clip.locked)
                .unwrap()
                .effective_notes(),
            vec![original]
        );
    }
    #[test]
    fn source_changes_invalidate_but_mixer_and_vst_state_changes_do_not() {
        let mut project = fixture();
        let target = instrument(&mut project);
        let settings = BassSettings {
            target: Some(target),
            ..Default::default()
        };
        let preview = generate(&project, &settings).unwrap();
        project.master_gain = 0.7;
        let track = project.find_track_mut(target).unwrap();
        track.gain = 0.5;
        track.pan = 0.2;
        track.plugin.as_mut().unwrap().state.push(9);
        assert_eq!(input_signature(&project, &settings), preview.signature);
        assert!(apply_candidate(&project, &preview, 0, Some(target)).is_ok());
        project.harmony[0].name = "Am7".into();
        assert!(
            apply_candidate(&project, &preview, 0, Some(target))
                .unwrap_err()
                .contains("changed")
        );
    }
    #[test]
    fn bass_audition_on_dedicated_idea_preview_preserves_saved_ownership() {
        let mut project = fixture();
        let owner = project.add_track(TrackKind::Idea);
        let target = instrument(&mut project);
        project.find_track_mut(target).unwrap().idea_preview_owner = Some(owner);
        project.validate().unwrap();
        let before = serde_json::to_vec(&project).unwrap();
        let preview = generate(
            &project,
            &BassSettings {
                target: Some(target),
                ..Default::default()
            },
        )
        .unwrap();
        let isolated = preview_project(&project, &preview, 0, Some(target)).unwrap();
        isolated.validate().unwrap();
        assert!(
            isolated
                .find_track(target)
                .unwrap()
                .idea_preview_owner
                .is_none()
        );
        assert!(
            !isolated.find_track(target).unwrap().clips[0]
                .effective_notes()
                .is_empty()
        );
        assert_eq!(serde_json::to_vec(&project).unwrap(), before);
    }

    #[test]
    fn audition_preserves_all_track_ids_plugin_states_and_metadata() {
        let mut project = fixture();
        let target = instrument(&mut project);
        let other = instrument(&mut project);
        project
            .find_track_mut(other)
            .unwrap()
            .clips
            .push(Clip::midi("Original", 0.0, 4.0, vec![note(60, 0.0, 4.0)]));
        let bus = crate::routing::add_bus(&mut project, "Silent original bass bus").unwrap();
        crate::routing::set_track_output(
            &mut project,
            target,
            crate::routing::RoutingDestination::Bus(bus),
        )
        .unwrap();
        project.routing.find_bus_mut(bus).unwrap().muted = true;
        let before = serde_json::to_value(&project).unwrap();
        let preview = generate(
            &project,
            &BassSettings {
                target: Some(target),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(preview_project(&project, &preview, 0, None).is_err());
        let isolated = preview_project(&project, &preview, 0, Some(target)).unwrap();
        assert_eq!(isolated.routing.buses.len(), 1);
        assert_eq!(isolated.routing.buses[0].id, bus);
        assert!(isolated.routing.buses[0].muted);
        assert!(!isolated.routing.buses[0].solo);
        assert_eq!(
            isolated.routing.track_route(target).unwrap().output,
            crate::routing::RoutingDestination::Master
        );
        assert_eq!(
            isolated
                .tracks
                .iter()
                .map(|track| track.id)
                .collect::<Vec<_>>(),
            project
                .tracks
                .iter()
                .map(|track| track.id)
                .collect::<Vec<_>>()
        );
        assert_eq!(
            serde_json::to_value(&isolated.harmony).unwrap(),
            before["harmony"]
        );
        assert_eq!(
            serde_json::to_value(&isolated.find_track(other).unwrap().clips).unwrap(),
            before["tracks"][1]["clips"]
        );
        for (source, copy) in project.tracks.iter().zip(&isolated.tracks) {
            assert_eq!(
                serde_json::to_value(&copy.plugin).unwrap(),
                serde_json::to_value(&source.plugin).unwrap()
            );
            assert_eq!(copy.muted, copy.id != target);
        }
        assert_eq!(serde_json::to_value(&project).unwrap(), before);
    }
    #[test]
    fn string_layout_constrains_actual_pitches_and_records_valid_frets() {
        let mut project = fixture();
        let target = instrument(&mut project);
        project.find_track_mut(target).unwrap().string_layout = Some(StringLayout {
            tuning: vec![40],
            max_fret: 12,
        });
        let preview = generate(
            &project,
            &BassSettings {
                target: Some(target),
                low_note: 28,
                high_note: 67,
                ..Default::default()
            },
        )
        .unwrap();
        for note in preview
            .candidates
            .iter()
            .flat_map(|candidate| &candidate.notes)
        {
            assert!((40..=52).contains(&note.pitch));
            assert_eq!(40 + note.string_position.unwrap().fret, note.pitch);
        }
        assert!(
            generate(
                &project,
                &BassSettings {
                    target: Some(target),
                    low_note: 12,
                    high_note: 28,
                    ..Default::default()
                }
            )
            .unwrap_err()
            .contains("playable")
        );
    }
    #[test]
    fn section_bass_activity_and_energy_shape_actual_music_and_staleness() {
        let mut project = fixture();
        let section = SongSection::new("Verse", 0.0, 16.0);
        let id = section.id;
        project.sections.push(section);
        let settings = BassSettings {
            section: Some(id),
            ..Default::default()
        };
        let sparse = generate(&project, &settings).unwrap();
        project.sections[0].design.bass_activity = 1.0;
        project.sections[0].design.energy = 1.0;
        let intense = generate(&project, &settings).unwrap();
        assert_ne!(music(&sparse), music(&intense));
        assert_ne!(sparse.signature, intense.signature);
        assert!(apply_candidate(&project, &sparse, 0, None).is_err());
        let before = input_signature(&project, &settings);
        project.sections[0].design.drum_activity = 0.1;
        assert_eq!(before, input_signature(&project, &settings));
    }
    #[test]
    fn invalid_controls_cancel_and_note_limits_fail_before_mutating_project() {
        let project = fixture();
        let before = serde_json::to_value(&project).unwrap();
        for settings in [
            BassSettings {
                activity: f32::NAN,
                ..Default::default()
            },
            BassSettings {
                start_beat: f64::INFINITY,
                ..Default::default()
            },
            BassSettings {
                low_note: 80,
                high_note: 30,
                ..Default::default()
            },
            BassSettings {
                max_leap: 0,
                ..Default::default()
            },
        ] {
            assert!(generate(&project, &settings).is_err());
        }
        assert!(
            generate_cancellable(&project, &BassSettings::default(), &AtomicBool::new(true))
                .unwrap_err()
                .contains("cancelled")
        );
        let mut long = project.clone();
        long.harmony = vec![chord("E", 0.0, 4096.0)];
        assert!(
            generate(
                &long,
                &BassSettings {
                    length_beats: 4096.0,
                    activity: 1.0,
                    syncopation: 1.0,
                    fill: 1.0,
                    genre: HarmonyGenre::JRock,
                    ..Default::default()
                }
            )
            .unwrap_err()
            .contains("8192")
        );
        assert_eq!(serde_json::to_value(&project).unwrap(), before);
    }
}
