//! Offline harmonic suggestions. Source recordings and edited MIDI remain intact.
use crate::ideas::{DETECTOR_VERSION, IdeaRole, source_signature};
use crate::model::{Clip, ClipContent, HarmonyEvent, Note, Project, Track, TrackKind};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use uuid::Uuid;

const EPS: f64 = 1e-7;
const MAX_CHORDS: usize = 64;
const MAX_EVIDENCE: usize = 262_144;

macro_rules! choices {
    ($name:ident { $($variant:ident => $label:literal),+ $(,)? }) => {
        impl $name {
            pub const ALL: &[Self] = &[$(Self::$variant),+];
            pub fn name(self) -> &'static str { match self { $(Self::$variant => $label),+ } }
        }
    };
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum HarmonyMode {
    Discover,
    FollowExisting,
    #[default]
    Generate,
}
choices!(HarmonyMode { Discover => "Discover harmony", FollowExisting => "Follow existing harmony", Generate => "Generate harmony" });
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TonalMode {
    #[default]
    Major,
    Minor,
    Dorian,
    Mixolydian,
    Lydian,
}
choices!(TonalMode { Major => "Major", Minor => "Minor", Dorian => "Dorian", Mixolydian => "Mixolydian", Lydian => "Lydian" });
impl TonalMode {
    pub fn intervals(self) -> &'static [u8] {
        match self {
            Self::Major => &[0, 2, 4, 5, 7, 9, 11],
            Self::Minor => &[0, 2, 3, 5, 7, 8, 10],
            Self::Dorian => &[0, 2, 3, 5, 7, 9, 10],
            Self::Mixolydian => &[0, 2, 4, 5, 7, 9, 10],
            Self::Lydian => &[0, 2, 4, 6, 7, 9, 11],
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum HarmonyGenre {
    ModernMetal,
    Djent,
    Shoegaze,
    #[default]
    PostRock,
    JRock,
    Pop,
    JapaneseMathRock,
}
choices!(HarmonyGenre { ModernMetal => "Modern metal", Djent => "Djent", Shoegaze => "Shoegaze", PostRock => "Post rock", JRock => "J-Rock / J-Pop", Pop => "Pop", JapaneseMathRock => "Japanese math rock" });
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum HarmonyMood {
    #[default]
    Neutral,
    Bright,
    Dark,
}
choices!(HarmonyMood { Neutral => "Neutral", Bright => "Bright", Dark => "Dark" });

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HarmonySettings {
    pub mode: HarmonyMode,
    pub start_beat: f64,
    pub length_beats: f64,
    pub section: Option<Uuid>,
    pub source_ids: Vec<Uuid>,
    pub root: u8,
    pub tonal_mode: TonalMode,
    pub auto_key: bool,
    #[serde(default)]
    pub auto_modal: bool,
    pub genre: HarmonyGenre,
    pub mood: HarmonyMood,
    pub complexity: f32,
    pub creativity: f32,
    pub seed: u64,
    pub bars_per_chord: u8,
    pub include_parts: bool,
}
impl Default for HarmonySettings {
    fn default() -> Self {
        Self {
            mode: HarmonyMode::Generate,
            start_beat: 0.0,
            length_beats: 16.0,
            section: None,
            source_ids: vec![],
            root: 0,
            tonal_mode: TonalMode::Major,
            auto_key: true,
            auto_modal: false,
            genre: HarmonyGenre::PostRock,
            mood: HarmonyMood::Neutral,
            complexity: 0.45,
            creativity: 0.45,
            seed: 812934,
            bars_per_chord: 1,
            include_parts: false,
        }
    }
}
impl HarmonySettings {
    pub fn validate(&self) -> Result<(), String> {
        if !self.start_beat.is_finite()
            || !(0.0..=1_000_000.0).contains(&self.start_beat)
            || !self.length_beats.is_finite()
            || !(0.001..=4096.0).contains(&self.length_beats)
            || !(self.start_beat + self.length_beats).is_finite()
            || self.start_beat + self.length_beats <= self.start_beat
        {
            return Err("Harmony needs a finite positive range of at most 4096 beats, starting within the first million beats".into());
        }
        if self.root >= 12 {
            return Err("Harmony key must be a pitch class from 0 to 11".into());
        }
        if !self.complexity.is_finite()
            || !(0.0..=1.0).contains(&self.complexity)
            || !self.creativity.is_finite()
            || !(0.0..=1.0).contains(&self.creativity)
        {
            return Err("Harmony complexity and creativity must be between 0 and 1".into());
        }
        if !(1..=4).contains(&self.bars_per_chord) {
            return Err("Choose 1–4 bars per chord".into());
        }
        if self.source_ids.len() > 256
            || self.source_ids.iter().collect::<HashSet<_>>().len() != self.source_ids.len()
        {
            return Err("Harmony source selection must contain at most 256 distinct takes".into());
        }
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChordQuality {
    #[default]
    Major,
    Minor,
    Diminished,
    Dominant7,
    Major7,
    Minor7,
    Sus2,
    Sus4,
    Power,
    Add9,
    Major9,
    Minor9,
    Diminished7,
    HalfDiminished7,
    Sixth,
    Minor6,
    Augmented,
}
choices!(ChordQuality { Major=>"Major", Minor=>"Minor", Diminished=>"Diminished", Dominant7=>"Dominant 7",
    Major7=>"Major 7", Minor7=>"Minor 7", Sus2=>"Sus 2", Sus4=>"Sus 4", Power=>"Power chord", Add9=>"Add 9",
    Major9=>"Major 9", Minor9=>"Minor 9", Diminished7=>"Diminished 7", HalfDiminished7=>"Half diminished 7", Sixth=>"Major 6", Minor6=>"Minor 6", Augmented=>"Augmented" });
impl ChordQuality {
    pub fn intervals(self) -> &'static [u8] {
        match self {
            Self::Major => &[0, 4, 7],
            Self::Minor => &[0, 3, 7],
            Self::Diminished => &[0, 3, 6],
            Self::Dominant7 => &[0, 4, 7, 10],
            Self::Major7 => &[0, 4, 7, 11],
            Self::Minor7 => &[0, 3, 7, 10],
            Self::Sus2 => &[0, 2, 7],
            Self::Sus4 => &[0, 5, 7],
            Self::Power => &[0, 7],
            Self::Add9 => &[0, 4, 7, 14],
            Self::Major9 => &[0, 4, 7, 11, 14],
            Self::Minor9 => &[0, 3, 7, 10, 14],
            Self::Diminished7 => &[0, 3, 6, 9],
            Self::HalfDiminished7 => &[0, 3, 6, 10],
            Self::Sixth => &[0, 4, 7, 9],
            Self::Minor6 => &[0, 3, 7, 9],
            Self::Augmented => &[0, 4, 8],
        }
    }
    fn suffix(self) -> &'static str {
        match self {
            Self::Major => "",
            Self::Minor => "m",
            Self::Diminished => "dim",
            Self::Dominant7 => "7",
            Self::Major7 => "maj7",
            Self::Minor7 => "m7",
            Self::Sus2 => "sus2",
            Self::Sus4 => "sus4",
            Self::Power => "5",
            Self::Add9 => "add9",
            Self::Major9 => "maj9",
            Self::Minor9 => "m9",
            Self::Diminished7 => "dim7",
            Self::HalfDiminished7 => "m7b5",
            Self::Sixth => "6",
            Self::Minor6 => "m6",
            Self::Augmented => "+",
        }
    }
    fn is_minor(self) -> bool {
        matches!(
            self,
            Self::Minor
                | Self::Minor7
                | Self::Minor9
                | Self::Diminished
                | Self::Diminished7
                | Self::HalfDiminished7
                | Self::Minor6
        )
    }
}
pub fn pitch_class_name(root: u8) -> &'static str {
    [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ]
    .get(root as usize)
    .copied()
    .unwrap_or("?")
}

/// Zero-based scale degree, transposed from a pitch-class tonic.
pub fn degree_root(root: u8, mode: TonalMode, degree: usize) -> u8 {
    (root % 12 + mode.intervals()[degree % 7]) % 12
}

/// Stack scale thirds, rather than assigning a major/minor template to a mode.
/// All five supported diatonic modes contain the four supported seventh types.
pub fn diatonic_quality(mode: TonalMode, degree: usize, seventh: bool) -> ChordQuality {
    let degree = degree % 7;
    let scale = mode.intervals();
    let interval = |step: usize| {
        let position = degree + step;
        scale[position % 7] + (position / 7) as u8 * 12 - scale[degree]
    };
    let third = interval(2);
    let fifth = interval(4);
    if seventh {
        match (third, fifth, interval(6)) {
            (4, 7, 11) => ChordQuality::Major7,
            (4, 7, 10) => ChordQuality::Dominant7,
            (3, 7, 10) => ChordQuality::Minor7,
            (3, 6, 10) => ChordQuality::HalfDiminished7,
            _ => unreachable!(
                "Supported diatonic modes have only major, dominant, minor or half-diminished sevenths"
            ),
        }
    } else {
        match (third, fifth) {
            (4, 7) => ChordQuality::Major,
            (3, 7) => ChordQuality::Minor,
            (3, 6) => ChordQuality::Diminished,
            _ => {
                unreachable!("Supported diatonic modes have only major, minor or diminished triads")
            }
        }
    }
}

pub fn tonic_quality(mode: TonalMode, seventh: bool) -> ChordQuality {
    diatonic_quality(mode, 0, seventh)
}

/// Neutral degree roots relative to the parallel major scale. Callers choose
/// upper/lower case and suffix from the actual chord quality. ASCII accidentals
/// keep the labels legible with the DAW's bundled fonts.
pub fn degree_roman(mode: TonalMode, degree: usize) -> &'static str {
    let labels = match mode {
        TonalMode::Major => ["I", "II", "III", "IV", "V", "VI", "VII"],
        TonalMode::Minor => ["I", "II", "bIII", "IV", "V", "bVI", "bVII"],
        TonalMode::Dorian => ["I", "II", "bIII", "IV", "V", "VI", "bVII"],
        TonalMode::Mixolydian => ["I", "II", "III", "IV", "V", "VI", "bVII"],
        TonalMode::Lydian => ["I", "II", "III", "#IV", "V", "VI", "VII"],
    };
    labels[degree % 7]
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChordData {
    pub root: u8,
    pub quality: ChordQuality,
    pub notes: Vec<u8>,
    pub roman: String,
    pub explanation: String,
    pub seed: u64,
}
impl ChordData {
    pub fn validate(&self) -> Result<(), String> {
        if self.root >= 12
            || !(2..=6).contains(&self.notes.len())
            || self.notes.iter().any(|pitch| *pitch > 127)
            || self.notes.windows(2).any(|pair| pair[0] >= pair[1])
        {
            return Err("Invalid harmony chord root or MIDI voicing".into());
        }
        let expected: BTreeSet<_> = self
            .quality
            .intervals()
            .iter()
            .map(|step| (self.root + step) % 12)
            .collect();
        let actual: BTreeSet<_> = self.notes.iter().map(|pitch| pitch % 12).collect();
        if expected != actual {
            return Err("Chord voicing must contain exactly the selected chord tones".into());
        }
        if self.roman.len() > 64 || self.explanation.len() > 4096 {
            return Err("Chord explanation exceeds the document limit".into());
        }
        Ok(())
    }
    pub fn name(&self) -> String {
        chord_label(self)
    }
}
pub fn chord_label(chord: &ChordData) -> String {
    let mut name = format!("{}{}", pitch_class_name(chord.root), chord.quality.suffix());
    if let Some(bass) = chord.notes.first().map(|pitch| pitch % 12)
        && bass != chord.root
    {
        name.push('/');
        name.push_str(pitch_class_name(bass));
    }
    name
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TonalCenter {
    pub root: u8,
    pub mode: TonalMode,
    pub score: f32,
}
impl TonalCenter {
    pub fn name(&self) -> String {
        format!("{} {}", pitch_class_name(self.root), self.mode.name())
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct LayerCompatibility {
    pub source: Uuid,
    pub track: Uuid,
    pub name: String,
    pub role: String,
    pub score: f32,
    pub notes: usize,
    pub warnings: Vec<String>,
}
#[derive(Clone, Debug)]
pub struct HarmonyCandidate {
    pub name: String,
    pub key: TonalCenter,
    pub chords: Vec<HarmonyEvent>,
    pub score: f32,
    pub compatibility: Vec<LayerCompatibility>,
    pub explanations: Vec<String>,
}
#[derive(Clone, Debug)]
pub struct HarmonyPreview {
    pub signature: String,
    pub settings: HarmonySettings,
    pub tonal_centers: Vec<TonalCenter>,
    pub candidates: Vec<HarmonyCandidate>,
    pub warnings: Vec<String>,
}
#[derive(Clone, Debug)]
struct EvidenceNote {
    pitch: u8,
    start: f64,
    end: f64,
    weight: f64,
    original: Note,
}
#[derive(Clone, Debug)]
struct Layer {
    source: Uuid,
    track: Uuid,
    name: String,
    role: String,
    kind: IdeaRole,
    notes: Vec<EvidenceNote>,
    warnings: Vec<String>,
}

fn cancelled(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Relaxed) {
        Err("Harmony analysis cancelled".into())
    } else {
        Ok(())
    }
}
fn intersects(a: f64, b: f64, start: f64, end: f64) -> bool {
    a < end - EPS && b > start + EPS
}
fn resolve_settings(
    project: &Project,
    settings: &HarmonySettings,
) -> Result<HarmonySettings, String> {
    settings.validate()?;
    let mut resolved = settings.clone();
    if let Some(id) = settings.section {
        let section = project
            .sections
            .iter()
            .find(|section| section.id == id)
            .ok_or("Selected song section no longer exists")?;
        resolved.start_beat = section.start_beat;
        resolved.length_beats = section.length_beats;
    }
    resolved.validate()?;
    Ok(resolved)
}

/// Defined FNV-1a over the actual harmonic inputs. Instrument state, mixer
/// gains, effects and unrelated MIDI edits do not change the evidence.
pub fn input_signature(project: &Project, settings: &HarmonySettings) -> String {
    let resolved = resolve_settings(project, settings).unwrap_or_else(|_| settings.clone());
    let end = resolved.start_beat + resolved.length_beats;
    let config = &resolved;
    let mut sources: Vec<_> = project
        .tracks
        .iter()
        .filter(|track| track.kind == TrackKind::Idea)
        .flat_map(|track| {
            track
                .clips
                .iter()
                .filter(move |clip| {
                    (config.source_ids.is_empty() || config.source_ids.contains(&clip.id))
                        && matches!(clip.content, ClipContent::Audio { .. })
                        && intersects(clip.start_beat, clip.end_beat(), config.start_beat, end)
                })
                .map(move |clip| {
                    (
                        clip.id,
                        track.id,
                        track.role.as_deref().unwrap_or("Melody"),
                        clip.start_beat,
                        clip.length_beats,
                        clip.locked,
                        source_signature(project, clip, track.role.as_deref().unwrap_or("Melody")),
                        project.raw_idea(clip.id),
                    )
                })
        })
        .collect();
    sources.sort_by_key(|entry| entry.0);
    let mut midi_sources: Vec<_> = project
        .tracks
        .iter()
        .filter(|track| track.kind == TrackKind::Midi)
        .flat_map(|track| {
            track
                .clips
                .iter()
                .filter(move |clip| {
                    config.source_ids.contains(&clip.id)
                        && intersects(clip.start_beat, clip.end_beat(), config.start_beat, end)
                })
                .map(move |clip| {
                    (
                        clip.id,
                        track.id,
                        track.role.as_deref().unwrap_or("Melody"),
                        clip.start_beat,
                        clip.length_beats,
                        clip.source_offset_beats,
                        clip.locked,
                        clip.effective_notes(),
                    )
                })
        })
        .collect();
    midi_sources.sort_by_key(|entry| entry.0);
    let mut harmony: Vec<_> = project
        .harmony
        .iter()
        .filter(|event| {
            intersects(
                event.start_beat,
                event.start_beat + event.length_beats,
                resolved.start_beat,
                end,
            )
        })
        .collect();
    harmony.sort_by_key(|event| event.id);
    let section = resolved
        .section
        .and_then(|id| project.sections.iter().find(|section| section.id == id));
    let bytes = serde_json::to_vec(&(
        1_u32,
        &resolved,
        project.bpm,
        project.time_signature,
        &project.tempo_map,
        section,
        sources,
        midi_sources,
        harmony,
    ))
    .unwrap_or_default();
    let hash = bytes
        .iter()
        .fold(14_695_981_039_346_656_037_u64, |hash, byte| {
            (hash ^ u64::from(*byte)).wrapping_mul(1_099_511_628_211)
        });
    format!("harmony-v1-{hash:016x}")
}
fn collect_layers(
    project: &Project,
    settings: &HarmonySettings,
    cancel: &AtomicBool,
) -> Result<(Vec<Layer>, Vec<String>), String> {
    let start = settings.start_beat;
    let end = start + settings.length_beats;
    let explicit = !settings.source_ids.is_empty();
    let mut found = HashSet::new();
    let mut layers = Vec::new();
    let mut warnings = Vec::new();
    let mut count = 0;
    for track in project
        .tracks
        .iter()
        .filter(|track| track.kind == TrackKind::Idea)
    {
        cancelled(cancel)?;
        let role = track.role.as_deref().unwrap_or("Melody");
        let kind = IdeaRole::classify(role);
        for clip in &track.clips {
            if explicit && !settings.source_ids.contains(&clip.id) {
                continue;
            }
            if !matches!(clip.content, ClipContent::Audio { .. })
                || !intersects(clip.start_beat, clip.end_beat(), start, end)
            {
                continue;
            }
            found.insert(clip.id);
            if !kind.supports_pitch() {
                if explicit {
                    return Err(format!(
                        "{}: drum/rhythm takes need Rhythm Capture and cannot supply harmonic pitches",
                        clip.name
                    ));
                }
                warnings.push(format!(
                    "{} excluded: unpitched rhythm is not a detected chord reference",
                    clip.name
                ));
                continue;
            }
            let Some(idea) = project.raw_idea(clip.id) else {
                if explicit || settings.mode == HarmonyMode::Discover {
                    return Err(format!(
                        "Analyze '{}' in Ideas before harmonic analysis",
                        clip.name
                    ));
                }
                continue;
            };
            let Some(analysis) = &idea.analysis else {
                if explicit || settings.mode == HarmonyMode::Discover {
                    return Err(format!(
                        "Analyze '{}' in Ideas before harmonic analysis",
                        clip.name
                    ));
                }
                continue;
            };
            if analysis.detector_version != DETECTOR_VERSION
                || analysis.signature != source_signature(project, clip, role)
            {
                return Err(format!(
                    "'{}' has stale pitch evidence. Re-analyze its current timing, tempo and role in Ideas",
                    clip.name
                ));
            }
            idea.validate()?;
            let average = if analysis.observations.is_empty() {
                0.0
            } else {
                analysis
                    .observations
                    .iter()
                    .map(|observation| f64::from(observation.confidence))
                    .sum::<f64>()
                    / analysis.observations.len() as f64
            };
            let mut notes = Vec::new();
            for (index, note) in analysis.notes.iter().enumerate() {
                if index % 256 == 0 {
                    cancelled(cancel)?;
                }
                let a = (clip.start_beat + note.start_beat).max(start);
                let b = (clip.start_beat + note.start_beat + note.length_beats)
                    .min(end)
                    .min(clip.end_beat());
                if b <= a + EPS || note.velocity <= 0.0 {
                    continue;
                }
                let periodicity = analysis
                    .observations
                    .get(index)
                    .filter(|_| analysis.notes.len() == analysis.raw_notes.len())
                    .map_or(average, |observation| f64::from(observation.confidence));
                // Periodicity weights detected evidence; it is not a probability
                // of a correct chord or of the performer's musical intention.
                notes.push(EvidenceNote {
                    pitch: note.pitch,
                    start: a,
                    end: b,
                    weight: 0.25 + periodicity.clamp(0.0, 1.0) * 0.75,
                    original: note.clone(),
                });
            }
            count += notes.len();
            if count > MAX_EVIDENCE {
                return Err("Select a smaller harmony range (too many detected notes)".into());
            }
            if notes.is_empty() {
                if explicit {
                    return Err(format!(
                        "'{}' has no interpreted pitches inside the selected range",
                        clip.name
                    ));
                }
                warnings.push(format!(
                    "{} excluded: no interpreted pitches inside this range",
                    clip.name
                ));
                continue;
            }
            let mut layer_warnings = Vec::new();
            if idea.settings.locked
                || idea.settings.lock_pitch
                || idea.settings.lock_rhythm
                || !idea.settings.locked_notes.is_empty()
                || !idea.settings.locked_phrases.is_empty()
            {
                layer_warnings.push(
                    "Locked interpreted pitches/timing are used as evidence and remain unchanged"
                        .into(),
                );
            }
            if average < 0.6 {
                layer_warnings.push(
                    "Pitch periodicity is weak; review this recording before committing harmony"
                        .into(),
                );
            }
            layers.push(Layer {
                source: clip.id,
                track: track.id,
                name: format!("{} · {}", track.name, clip.name),
                role: role.into(),
                kind,
                notes,
                warnings: layer_warnings,
            });
        }
    }
    if explicit {
        for track in &project.tracks {
            for clip in &track.clips {
                if !settings.source_ids.contains(&clip.id)
                    || !intersects(clip.start_beat, clip.end_beat(), start, end)
                {
                    continue;
                }
                if track.kind == TrackKind::Audio {
                    return Err(format!(
                        "'{}' is an ordinary audio clip. Copy/import it onto an Idea layer and analyze its pitches first",
                        clip.name
                    ));
                }
                if track.kind != TrackKind::Midi {
                    continue;
                }
                cancelled(cancel)?;
                found.insert(clip.id);
                let role = track.role.as_deref().unwrap_or("Melody");
                let kind = IdeaRole::classify(role);
                if !kind.supports_pitch() {
                    return Err(format!(
                        "'{}' is an unpitched drum/rhythm MIDI reference",
                        clip.name
                    ));
                }
                let notes: Vec<_> = clip
                    .effective_notes()
                    .into_iter()
                    .filter_map(|note| {
                        let a = (clip.start_beat + note.start_beat).max(start);
                        let b = (clip.start_beat + note.start_beat + note.length_beats).min(end);
                        (b > a + EPS && note.velocity > 0.0).then_some(EvidenceNote {
                            pitch: note.pitch,
                            start: a,
                            end: b,
                            weight: 1.0,
                            original: note,
                        })
                    })
                    .collect();
                if notes.is_empty() {
                    return Err(format!(
                        "'{}' has no MIDI pitches in the selected range",
                        clip.name
                    ));
                }
                count += notes.len();
                if count > MAX_EVIDENCE {
                    return Err("Select a smaller harmony range (too many reference notes)".into());
                }
                layers.push(Layer{source:clip.id,track:track.id,name:format!("{} · {}",track.name,clip.name),role:role.into(),kind,notes,
                    warnings:vec!["Explicit MIDI reference: these edited pitches are intentional evidence, with no detector confidence assigned".into()]});
            }
        }
        if let Some(id) = settings.source_ids.iter().find(|id| !found.contains(id)) {
            return Err(format!(
                "Selected reference take {id} is missing or outside the chosen range"
            ));
        }
    }
    layers.sort_by_key(|layer| layer.source);
    Ok((layers, warnings))
}
fn scale_contains(key: &TonalCenter, pc: u8) -> bool {
    key.mode.intervals().contains(&((pc + 12 - key.root) % 12))
}
fn role_weight(role: IdeaRole) -> f64 {
    match role {
        IdeaRole::Bass => 1.15,
        IdeaRole::ChordRoot => 1.2,
        IdeaRole::RhythmGuitar => 1.05,
        _ => 1.0,
    }
}
fn tonal_score(key: &TonalCenter, layers: &[Layer]) -> f32 {
    let mut total = 0.0;
    let mut fit = 0.0;
    let mut char_weight = 0.0;
    let third = key.mode.intervals()[2];
    let modal_characteristic = match key.mode {
        TonalMode::Dorian => Some(9),
        TonalMode::Mixolydian => Some(10),
        TonalMode::Lydian => Some(6),
        TonalMode::Major | TonalMode::Minor => None,
    };
    for layer in layers {
        for note in &layer.notes {
            let weight = (note.end - note.start) * note.weight * role_weight(layer.kind);
            let delta = (note.pitch % 12 + 12 - key.root) % 12;
            let tonic_anchor = delta == 0 && (note.start <= 0.5 || layer.kind == IdeaRole::Bass);
            if modal_characteristic == Some(delta) {
                char_weight += weight;
            }
            let support = if !scale_contains(key, note.pitch % 12) {
                0.08
            } else if tonic_anchor {
                1.08
            } else if delta == 0 {
                1.0
            } else if modal_characteristic == Some(delta) {
                0.95
            } else if delta == third || delta == 7 {
                0.93
            } else {
                0.8
            };
            fit += weight * support;
            total += weight;
        }
    }
    if total <= EPS {
        0.0
    } else {
        let mut score = fit / total;
        if modal_characteristic.is_some() {
            if char_weight >= total * 0.05 {
                score += 0.015;
            } else {
                // Avoid preferring a modal label over Major/Minor on ambiguous pentatonics.
                score -= 0.025;
            }
        }
        score.clamp(0.0, 1.0) as f32
    }
}
fn roman(root: u8, quality: ChordQuality, key: &TonalCenter) -> String {
    let delta = (root + 12 - key.root) % 12;
    let degrees = match key.mode {
        TonalMode::Major => [
            "I", "bII", "II", "bIII", "III", "IV", "bV", "V", "bVI", "VI", "bVII", "VII",
        ],
        TonalMode::Minor => [
            "I", "bII", "II", "III", "#III", "IV", "bV", "V", "VI", "#VI", "VII", "#VII",
        ],
        TonalMode::Dorian | TonalMode::Mixolydian | TonalMode::Lydian => [
            "I", "bII", "II", "bIII", "III", "IV", "bV", "V", "bVI", "VI", "bVII", "VII",
        ],
    };
    // Retain historical Major/Minor labels exactly; new modal labels use the
    // parallel-major convention, including the raised fourth in Lydian.
    let degree = if matches!(
        key.mode,
        TonalMode::Dorian | TonalMode::Mixolydian | TonalMode::Lydian
    ) {
        key.mode
            .intervals()
            .iter()
            .position(|&interval| interval == delta)
            .map_or(degrees[delta as usize], |index| {
                degree_roman(key.mode, index)
            })
    } else {
        degrees[delta as usize]
    };
    let mut label = if quality.is_minor() {
        degree.to_lowercase()
    } else {
        degree.into()
    };
    let suffix = match quality {
        ChordQuality::Major | ChordQuality::Minor => "",
        ChordQuality::Diminished => "°",
        ChordQuality::Diminished7 => "°7",
        ChordQuality::HalfDiminished7 => "ø7",
        ChordQuality::Minor7 => "7",
        ChordQuality::Minor9 => "9",
        ChordQuality::Minor6 => "6",
        _ => quality.suffix(),
    };
    label.push_str(suffix);
    label
}
fn root_voicing(root: u8, quality: ChordQuality, base: u8) -> Vec<u8> {
    quality
        .intervals()
        .iter()
        .map(|interval| base + root + interval)
        .collect()
}
fn voiced(root: u8, quality: ChordQuality, previous: Option<&[u8]>, variant: usize) -> Vec<u8> {
    let basic = root_voicing(root, quality, 48);
    if variant == 2 {
        let mut open = basic;
        if open.len() >= 2 {
            open[1] += 12;
            open.sort_unstable();
        }
        return open;
    }
    let Some(previous) = previous else {
        if variant == 1 {
            return basic.into_iter().map(|pitch| pitch + 12).collect();
        }
        return basic;
    };
    let mut choices = Vec::new();
    for octave in [36, 48, 60] {
        let notes = root_voicing(root, quality, octave);
        for inversion in 0..notes.len() {
            let mut rotated = notes.clone();
            for pitch in rotated.iter_mut().take(inversion) {
                *pitch += 12;
            }
            rotated.sort_unstable();
            rotated.dedup();
            let motion: u32 = rotated
                .iter()
                .enumerate()
                .map(|(i, pitch)| u32::from(pitch.abs_diff(previous[i.min(previous.len() - 1)])))
                .sum();
            choices.push((motion, rotated));
        }
    }
    choices.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
    choices[variant.min(choices.len() - 1)].1.clone()
}
fn describe_chord(
    root: u8,
    quality: ChordQuality,
    key: &TonalCenter,
    genre: HarmonyGenre,
) -> String {
    let in_key = quality
        .intervals()
        .iter()
        .all(|interval| scale_contains(key, (root + interval) % 12));
    format!(
        "{} in {}. {} {}; voicing retains every chord tone. Original {} suggestion, not a transcribed guitar chord.",
        roman(root, quality, key),
        key.name(),
        if in_key {
            "Diatonic"
        } else {
            "Borrowed or color"
        },
        quality.name().to_lowercase(),
        genre.name()
    )
}
fn make_event(
    span: (f64, f64),
    root: u8,
    quality: ChordQuality,
    key: &TonalCenter,
    settings: &HarmonySettings,
    previous: Option<&[u8]>,
    variant: usize,
) -> HarmonyEvent {
    let (start, length) = span;
    let chord = ChordData {
        root,
        quality,
        notes: voiced(root, quality, previous, variant),
        roman: roman(root, quality, key),
        explanation: describe_chord(root, quality, key, settings.genre),
        seed: derive_seed(settings.seed, start.to_bits(), variant as u64),
    };
    HarmonyEvent {
        id: Uuid::new_v4(),
        name: chord.name(),
        start_beat: start,
        length_beats: length,
        locked: false,
        chord: Some(chord),
    }
}
// Independent SplitMix64 streams keep unrelated generation from advancing this
// section's randomness. No global generator or OS entropy changes the music.
fn derive_seed(seed: u64, window: u64, layer: u64) -> u64 {
    let mut z =
        seed ^ window.wrapping_mul(0x9e3779b97f4a7c15) ^ layer.wrapping_mul(0xd1b54a32d192ed03);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    z ^ (z >> 31)
}
fn random_unit(seed: u64, window: usize, salt: usize) -> f32 {
    (derive_seed(seed, window as u64, salt as u64) >> 40) as f32 / 16_777_216.0
}
fn chord_fit(data: &ChordData, start: f64, end: f64, layers: &[Layer]) -> f64 {
    let mut fit = 0.0;
    let mut total = 0.0;
    for layer in layers {
        for note in &layer.notes {
            let overlap = (note.end.min(end) - note.start.max(start)).max(0.0);
            if overlap <= EPS {
                continue;
            }
            let weight = overlap * note.weight * role_weight(layer.kind);
            let interval = (note.pitch % 12 + 12 - data.root) % 12;
            let chord_tone = data
                .quality
                .intervals()
                .iter()
                .any(|step| step % 12 == interval);
            // A bass third/fifth supports the harmony equally to a root. Foreign
            // sustained bass pitches remain visible rather than silently rewritten.
            let support = if chord_tone {
                1.0
            } else if layer.kind == IdeaRole::Bass {
                0.18
            } else if [2, 5, 9].contains(&interval) {
                0.52
            } else {
                0.12
            };
            fit += support * weight;
            total += weight;
        }
    }
    if total <= EPS { 0.5 } else { fit / total }
}

fn parse_root(text: &str) -> Result<(u8, &str), String> {
    let mut chars = text.char_indices();
    let Some((_, letter)) = chars.next() else {
        return Err("Chord label is empty".into());
    };
    let mut root: i16 = match letter.to_ascii_uppercase() {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => {
            return Err(format!(
                "Unsupported chord label '{text}': use a note name, e.g. Dmaj7 or A/C#"
            ));
        }
    };
    let mut consumed = letter.len_utf8();
    if let Some((offset, accidental)) = chars.next() {
        if accidental == '#' || accidental == '♯' {
            root += 1;
            consumed = offset + accidental.len_utf8();
        } else if accidental == 'b' || accidental == '♭' {
            root -= 1;
            consumed = offset + accidental.len_utf8();
        }
    }
    Ok((root.rem_euclid(12) as u8, &text[consumed..]))
}
/// Parse real labels; unknown names never become fabricated C-major chords.
pub fn parse_chord(label: &str) -> Result<ChordData, String> {
    let (root, rest) = parse_root(label.trim())?;
    let mut pieces = rest.split('/');
    let raw_suffix = pieces.next().unwrap_or_default().trim();
    let suffix = raw_suffix.to_ascii_lowercase();
    let quality = if raw_suffix == "M7" {
        ChordQuality::Major7
    } else if raw_suffix == "M9" {
        ChordQuality::Major9
    } else {
        match suffix.as_str() {
            "" | "maj" | "major" => ChordQuality::Major,
            "m" | "min" | "minor" | "-" => ChordQuality::Minor,
            "dim" | "°" => ChordQuality::Diminished,
            "7" | "dom7" => ChordQuality::Dominant7,
            "maj7" | "major7" | "△7" | "Δ7" => ChordQuality::Major7,
            "m7" | "min7" | "minor7" => ChordQuality::Minor7,
            "sus2" => ChordQuality::Sus2,
            "sus" | "sus4" => ChordQuality::Sus4,
            "5" => ChordQuality::Power,
            "add9" => ChordQuality::Add9,
            "maj9" | "major9" => ChordQuality::Major9,
            "m9" | "min9" => ChordQuality::Minor9,
            "dim7" | "°7" => ChordQuality::Diminished7,
            "m7b5" | "ø7" => ChordQuality::HalfDiminished7,
            "6" | "maj6" => ChordQuality::Sixth,
            "m6" | "min6" => ChordQuality::Minor6,
            "+" | "aug" | "augmented" => ChordQuality::Augmented,
            _ => {
                return Err(format!(
                    "Unsupported chord '{label}'. Use major, minor, dim, aug/+, 5, 6, 7, maj7, m7, sus2/4, add9, maj9 or m9"
                ));
            }
        }
    };
    let mut notes = root_voicing(root, quality, 48);
    if let Some(bass_text) = pieces.next() {
        let (bass, extra) = parse_root(bass_text.trim())?;
        if !extra.trim().is_empty() || pieces.next().is_some() {
            return Err(format!("Unsupported slash bass in '{label}'"));
        }
        if !notes.iter().any(|pitch| pitch % 12 == bass) {
            return Err(format!(
                "Slash bass in '{label}' is not a chord tone; choose a supported inversion"
            ));
        }
        notes.retain(|pitch| pitch % 12 != bass);
        notes.push(36 + bass);
        notes.sort_unstable();
    }
    let chord = ChordData {
        root,
        quality,
        notes,
        roman: String::new(),
        explanation: format!("Interpreted user-authored chord label {label}"),
        seed: 0,
    };
    chord.validate()?;
    Ok(chord)
}
fn event_data(event: &HarmonyEvent) -> Result<ChordData, String> {
    let parsed = parse_chord(&event.name)?;
    if let Some(data) = &event.chord {
        data.validate()?;
        if data.root != parsed.root
            || data.quality != parsed.quality
            || data.notes.first().map(|pitch| pitch % 12)
                != parsed.notes.first().map(|pitch| pitch % 12)
        {
            return Err(format!(
                "Chord '{}' has inconsistent typed data; correct its label or regenerate it",
                event.name
            ));
        }
        Ok(data.clone())
    } else {
        Ok(parsed)
    }
}

fn locked_events(
    project: &Project,
    settings: &HarmonySettings,
) -> Result<Vec<HarmonyEvent>, String> {
    let end = settings.start_beat + settings.length_beats;
    let mut locks: Vec<_> = project
        .harmony
        .iter()
        .filter(|event| {
            event.locked
                && intersects(
                    event.start_beat,
                    event.start_beat + event.length_beats,
                    settings.start_beat,
                    end,
                )
        })
        .cloned()
        .collect();
    locks.sort_by(|a, b| a.start_beat.total_cmp(&b.start_beat));
    for event in &locks {
        event_data(event).map_err(|error| {
            format!("Locked chord: {error}. Correct or unlock it before generation")
        })?;
    }
    if locks
        .windows(2)
        .any(|pair| pair[0].start_beat + pair[0].length_beats > pair[1].start_beat + EPS)
    {
        return Err("Locked chords overlap; correct their ranges before generation".into());
    }
    Ok(locks)
}
fn slots(
    project: &Project,
    settings: &HarmonySettings,
    locks: &[HarmonyEvent],
) -> Result<Vec<(f64, f64)>, String> {
    let start = settings.start_beat;
    let end = start + settings.length_beats;
    let step = project.beats_per_bar() * f64::from(settings.bars_per_chord);
    if (settings.length_beats / step).ceil() as usize > MAX_CHORDS {
        return Err("Select at most 64 chords, or increase bars per chord".into());
    }
    let mut boundaries = vec![start, end];
    let mut beat = start + step;
    while beat < end - EPS {
        boundaries.push(beat);
        beat += step;
    }
    for lock in locks {
        boundaries.push(lock.start_beat.max(start));
        boundaries.push((lock.start_beat + lock.length_beats).min(end));
    }
    boundaries.sort_by(f64::total_cmp);
    boundaries.dedup_by(|a, b| (*a - *b).abs() < EPS);
    let result: Vec<_> = boundaries
        .windows(2)
        .map(|pair| (pair[0], pair[1]))
        .filter(|(a, b)| {
            !locks.iter().any(|lock| {
                *a >= lock.start_beat - EPS && *b <= lock.start_beat + lock.length_beats + EPS
            })
        })
        .collect();
    if result.len() + locks.len() > MAX_CHORDS {
        return Err(
            "Chord locks split this range into more than 64 events; select a smaller range".into(),
        );
    }
    Ok(result)
}
fn degree_quality(degree: usize, key: &TonalCenter) -> ChordQuality {
    diatonic_quality(key.mode, degree, false)
}
fn profile(settings: &HarmonySettings, variant: usize) -> [usize; 8] {
    let mut degrees = match (settings.genre, variant) {
        (HarmonyGenre::ModernMetal, 0) => [0, 5, 3, 6, 0, 2, 3, 4],
        (HarmonyGenre::ModernMetal, 1) => [0, 6, 5, 3, 0, 3, 6, 4],
        (HarmonyGenre::ModernMetal, _) => [5, 3, 0, 4, 5, 6, 3, 0],
        (HarmonyGenre::Djent, 0) => [0, 0, 5, 3, 0, 2, 6, 4],
        (HarmonyGenre::Djent, 1) => [0, 3, 0, 6, 0, 5, 2, 4],
        (HarmonyGenre::Djent, _) => [5, 0, 3, 0, 6, 0, 4, 0],
        (HarmonyGenre::Shoegaze, 0) => [0, 2, 3, 5, 0, 3, 1, 4],
        (HarmonyGenre::Shoegaze, 1) => [5, 3, 0, 2, 5, 1, 3, 0],
        (HarmonyGenre::Shoegaze, _) => [3, 0, 5, 2, 3, 1, 4, 0],
        (HarmonyGenre::PostRock, 0) => [0, 5, 3, 4, 0, 2, 3, 0],
        (HarmonyGenre::PostRock, 1) => [5, 3, 0, 4, 1, 3, 5, 0],
        (HarmonyGenre::PostRock, _) => [3, 0, 2, 5, 3, 1, 4, 0],
        (HarmonyGenre::JRock, 0) => [3, 4, 2, 5, 1, 4, 0, 0],
        (HarmonyGenre::JRock, 1) => [5, 3, 4, 0, 3, 4, 2, 5],
        (HarmonyGenre::JRock, _) => [1, 4, 0, 5, 3, 4, 2, 0],
        (HarmonyGenre::Pop, 0) => [0, 4, 5, 3, 0, 4, 3, 0],
        (HarmonyGenre::Pop, 1) => [5, 3, 0, 4, 5, 1, 4, 0],
        (HarmonyGenre::Pop, _) => [0, 5, 1, 4, 3, 4, 0, 0],
        // The new genre uses its actual connected graph below. This fallback
        // keeps the finite degree-profile contract exhaustive.
        (HarmonyGenre::JapaneseMathRock, _) => [0, 2, 5, 1, 3, 4, 6, 0],
    };
    if settings.mood == HarmonyMood::Dark {
        degrees.rotate_left(2);
    }
    if settings.mood == HarmonyMood::Bright {
        degrees.rotate_left(1);
    }
    degrees
}
fn extended(
    quality: ChordQuality,
    degree: usize,
    settings: &HarmonySettings,
    slot: usize,
    variant: usize,
    mode: TonalMode,
) -> ChordQuality {
    let texture = matches!(
        settings.genre,
        HarmonyGenre::Shoegaze | HarmonyGenre::PostRock
    );
    if matches!(
        mode,
        TonalMode::Dorian | TonalMode::Mixolydian | TonalMode::Lydian
    ) {
        let root = mode.intervals()[degree % 7];
        let contained = |candidate: ChordQuality| {
            candidate
                .intervals()
                .iter()
                .all(|&interval| mode.intervals().contains(&((root + interval) % 12)))
        };
        if matches!(
            settings.genre,
            HarmonyGenre::ModernMetal | HarmonyGenre::Djent
        ) && settings.complexity < 0.45
            && contained(ChordQuality::Power)
        {
            return ChordQuality::Power;
        }
        let chance = settings.complexity * if texture { 1.25 } else { 0.8 };
        if random_unit(settings.seed, slot, variant + 401) >= chance {
            return quality;
        }
        let seventh = diatonic_quality(mode, degree, true);
        let color = match seventh {
            ChordQuality::Major7 if texture && settings.complexity > 0.65 => ChordQuality::Major9,
            ChordQuality::Minor7 if texture && settings.complexity > 0.65 => ChordQuality::Minor9,
            _ => seventh,
        };
        return if contained(color) { color } else { seventh };
    }
    if matches!(
        settings.genre,
        HarmonyGenre::ModernMetal | HarmonyGenre::Djent
    ) && settings.complexity < 0.45
    {
        return ChordQuality::Power;
    }
    let chance = settings.complexity * if texture { 1.25 } else { 0.8 };
    if random_unit(settings.seed, slot, variant + 401) >= chance {
        return quality;
    }
    match quality {
        ChordQuality::Major if texture && settings.complexity > 0.65 => ChordQuality::Major9,
        ChordQuality::Major if degree == 4 && settings.tonal_mode == TonalMode::Major => {
            ChordQuality::Dominant7
        }
        ChordQuality::Major => ChordQuality::Major7,
        ChordQuality::Minor if texture && settings.complexity > 0.65 => ChordQuality::Minor9,
        ChordQuality::Minor => ChordQuality::Minor7,
        ChordQuality::Diminished => ChordQuality::HalfDiminished7,
        _ => quality,
    }
}
fn build_candidate(
    settings: &HarmonySettings,
    key: TonalCenter,
    layers: &[Layer],
    locks: &[HarmonyEvent],
    windows: &[(f64, f64)],
    variant: usize,
    cancel: &AtomicBool,
) -> Result<HarmonyCandidate, String> {
    if settings.genre == HarmonyGenre::JapaneseMathRock {
        return build_math_candidate(settings, key, layers, locks, windows, variant, cancel);
    }
    let mut chords = locks.to_vec();
    let degrees = profile(settings, variant);
    let mut previous: Option<Vec<u8>> = None;
    for (slot, (start, end)) in windows.iter().copied().enumerate() {
        cancelled(cancel)?;
        let mut degree = degrees[slot % degrees.len()];
        if random_unit(settings.seed, slot + 29, variant + 19) < settings.creativity * 0.5 {
            degree = (degree
                + (derive_seed(settings.seed, start.to_bits(), variant as u64 + 12) % 6 + 1)
                    as usize)
                % 7;
        }
        let root = (key.root + key.mode.intervals()[degree]) % 12;
        let quality = extended(
            degree_quality(degree, &key),
            degree,
            settings,
            slot,
            variant,
            key.mode,
        );
        let mut event = make_event(
            (start, end - start),
            root,
            quality,
            &key,
            settings,
            previous.as_deref(),
            variant,
        );
        if settings.mode == HarmonyMode::Discover {
            let mut alternatives = Vec::new();
            for alt_degree in 0..7 {
                cancelled(cancel)?;
                let root = (key.root + key.mode.intervals()[alt_degree]) % 12;
                let quality = extended(
                    degree_quality(alt_degree, &key),
                    alt_degree,
                    settings,
                    slot,
                    variant,
                    key.mode,
                );
                let alternative = make_event(
                    (start, end - start),
                    root,
                    quality,
                    &key,
                    settings,
                    previous.as_deref(),
                    variant,
                );
                let data = alternative.chord.as_ref().unwrap();
                let fit = chord_fit(data, start, end, layers);
                let preferred = if alt_degree == degree { 0.055 } else { 0.0 };
                let motion = previous.as_deref().map_or(0.0, |prior| {
                    data.notes
                        .iter()
                        .enumerate()
                        .map(|(i, pitch)| f64::from(pitch.abs_diff(prior[i.min(prior.len() - 1)])))
                        .sum::<f64>()
                        / 400.0
                });
                let color = f64::from(random_unit(
                    settings.seed,
                    slot + 83,
                    alt_degree + variant * 37,
                )) * f64::from(settings.creativity)
                    * 0.045;
                alternatives.push((fit + preferred - motion + color, alternative));
            }
            alternatives.sort_by(|a, b| b.0.total_cmp(&a.0));
            event = alternatives.remove(0).1;
        }
        previous = Some(event.chord.as_ref().unwrap().notes.clone());
        chords.push(event);
    }
    chords.sort_by(|a, b| a.start_beat.total_cmp(&b.start_beat));
    let mut candidate=HarmonyCandidate{name:["A · Grounded","B · Alternative","C · Open color"][variant].into(),key,chords,score:0.0,compatibility:vec![],
        explanations:vec![format!("Original {} / {} profile. The seed varies unlocked chord choices and voicings.",settings.genre.name(),settings.mood.name()),
            "Compatibility measures duration-weighted chord-tone fit. Detector periodicity weights observations; it is not calibrated musical confidence.".into()]};
    score_with_layers(settings, &mut candidate, layers)?;
    Ok(candidate)
}

/// Explore the same explicit connections as Chord Map. Surprise comes from
/// shared-tone/chromatic alternatives and deterministic history, rather than
/// unconstrained random roots or a copied artist progression.
fn build_math_candidate(
    settings: &HarmonySettings,
    key: TonalCenter,
    layers: &[Layer],
    locks: &[HarmonyEvent],
    windows: &[(f64, f64)],
    variant: usize,
    cancel: &AtomicBool,
) -> Result<HarmonyCandidate, String> {
    use crate::chord_map::{
        ChordId, GraphOptions, MapStyle, build_graph, choose_next, voice_chord_for_style,
    };
    let options = GraphOptions {
        key_root: key.root,
        mode: key.mode,
        style: MapStyle::JapaneseMathRock,
        chromatic: settings.creativity >= 0.5,
        borrowed: settings.creativity >= 0.25,
        secondary_dominants: settings.creativity >= 0.75,
        sevenths: settings.complexity >= 0.4,
        selected: None,
    };
    let mut graph = build_graph(options);
    let mut chords = locks.to_vec();
    let mut recent = Vec::new();
    for (start, end) in windows.iter().copied() {
        cancelled(cancel)?;
        // A retained chord is the actual preceding musical event, including
        // locks between generated windows. An unfamiliar locked chord gets
        // explicit custom graph links; its identity and voicing stay intact.
        let preceding = chords
            .iter()
            .filter(|event| event.start_beat + event.length_beats <= start + EPS)
            .max_by(|a, b| {
                (a.start_beat + a.length_beats).total_cmp(&(b.start_beat + b.length_beats))
            })
            .map(event_data)
            .transpose()?;
        let previous_id = preceding
            .as_ref()
            .map(|chord| ChordId::new(chord.root, chord.quality));
        if let Some(id) = previous_id
            && graph.node(id).is_none()
        {
            graph = build_graph(GraphOptions {
                selected: Some(id),
                ..options
            });
        }
        let current = previous_id.unwrap_or_else(|| graph.tonic());
        let step_seed = derive_seed(settings.seed, start.to_bits(), 0x4d41_5448 + variant as u64);
        let proposed = if preceding.is_none() && variant == 0 {
            current
        } else {
            choose_next(&graph, current, &recent, step_seed).unwrap_or(current)
        };
        let previous = preceding
            .as_ref()
            .map_or(&[][..], |chord| chord.notes.as_slice());
        let mut choice = proposed;
        if settings.mode == HarmonyMode::Discover && !layers.is_empty() {
            // Evidence can select a better-supported outgoing connection, but
            // never invent a disconnected root to maximize the fit number.
            let mut best = f64::NEG_INFINITY;
            for id in std::iter::once(proposed).chain(graph.outgoing(current).map(|edge| edge.to)) {
                cancelled(cancel)?;
                let data = ChordData {
                    root: id.root,
                    quality: id.quality,
                    notes: voice_chord_for_style(id, previous, options.style),
                    roman: roman(id.root, id.quality, &key),
                    explanation: String::new(),
                    seed: step_seed,
                };
                let preference = if id == proposed { 0.035 } else { 0.0 };
                let fit = chord_fit(&data, start, end, layers) + preference;
                if fit > best {
                    best = fit;
                    choice = id;
                }
            }
        }
        let relationship = graph.edge(current, choice).map_or_else(
            || "Begins or holds the selected home/anchor chord.".to_string(),
            |edge| {
                edge.relations
                    .iter()
                    .take(2)
                    .map(|relation| relation.explanation.as_str())
                    .collect::<Vec<_>>()
                    .join(" ")
            },
        );
        let chord = ChordData {
            root: choice.root,
            quality: choice.quality,
            notes: voice_chord_for_style(choice, previous, options.style),
            roman: roman(choice.root, choice.quality, &key),
            explanation: format!(
                "{} {}",
                describe_chord(choice.root, choice.quality, &key, settings.genre),
                relationship
            ),
            seed: step_seed,
        };
        chord.validate()?;
        chords.push(HarmonyEvent {
            id: Uuid::new_v4(),
            name: chord.name(),
            start_beat: start,
            length_beats: end - start,
            locked: false,
            chord: Some(chord),
        });
        recent.push(choice);
    }
    chords.sort_by(|a, b| a.start_beat.total_cmp(&b.start_beat));
    let mut candidate = HarmonyCandidate {
        name: ["A · Connected home", "B · Connected color", "C · Connected surprise"][variant].into(),
        key,
        chords,
        score: 0.0,
        compatibility: vec![],
        explanations: vec![
            "Uses Chord Map's Japanese Math Rock maj9/m9/suspended palette, real connected branches, recent-chord avoidance and spread native voicings. These are original exploration heuristics, not Ichika Nito transcriptions or genre statistics.".into(),
            format!("Creativity selects {}. The seed chooses among available connections; it does not claim to model an artist's performance.", if options.chromatic { "all twelve roots with explained chromatic color" } else if options.borrowed { "the home scale and optional parallel colors" } else { "the home scale" }),
            "Compatibility measures duration-weighted chord-tone fit. Detector periodicity weights observations; it is not calibrated musical confidence.".into(),
        ],
    };
    score_with_layers(settings, &mut candidate, layers)?;
    Ok(candidate)
}
fn score_with_layers(
    settings: &HarmonySettings,
    candidate: &mut HarmonyCandidate,
    layers: &[Layer],
) -> Result<(), String> {
    let start = settings.start_beat;
    let end = start + settings.length_beats;
    let data: Vec<_> = candidate
        .chords
        .iter()
        .map(event_data)
        .collect::<Result<_, _>>()?;
    candidate.compatibility.clear();
    let mut weighted_score = 0.0;
    let mut total = 0.0;
    for layer in layers {
        let mut covered = 0.0;
        let mut fit = 0.0;
        for note in &layer.notes {
            for (event, chord) in candidate.chords.iter().zip(&data) {
                let overlap = (note.end.min(event.start_beat + event.length_beats).min(end)
                    - note.start.max(event.start_beat).max(start))
                .max(0.0);
                if overlap <= EPS {
                    continue;
                }
                let interval = (note.pitch % 12 + 12 - chord.root) % 12;
                let is_tone = chord
                    .quality
                    .intervals()
                    .iter()
                    .any(|step| step % 12 == interval);
                let support = if is_tone {
                    1.0
                } else if layer.kind == IdeaRole::Bass {
                    0.18
                } else if scale_contains(&candidate.key, note.pitch % 12) {
                    0.55
                } else {
                    0.12
                };
                let weight = overlap * note.weight;
                fit += support * weight;
                covered += weight;
            }
        }
        let score = if covered <= EPS {
            0.0
        } else {
            (fit / covered) as f32
        };
        let mut warnings = layer.warnings.clone();
        if score < 0.65 {
            warnings.push("Sustained reference pitches conflict with some suggested chords. Review/correct the candidate; the source part is preserved.".into());
        }
        candidate.compatibility.push(LayerCompatibility {
            source: layer.source,
            track: layer.track,
            name: layer.name.clone(),
            role: layer.role.clone(),
            score: score.clamp(0.0, 1.0),
            notes: layer.notes.len(),
            warnings,
        });
        weighted_score += f64::from(score) * covered * role_weight(layer.kind);
        total += covered * role_weight(layer.kind);
    }
    candidate.score = if total > EPS {
        (weighted_score / total).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    if layers.is_empty()
        && !candidate
            .explanations
            .iter()
            .any(|text| text.contains("No pitch evidence"))
    {
        candidate.explanations.push("No pitch evidence was scored. Suggestions use the chosen key and original style rules; 0% means unscored.".into());
    }
    Ok(())
}
fn follow_existing(
    project: &Project,
    settings: &HarmonySettings,
    key: &TonalCenter,
    layers: &[Layer],
    cancel: &AtomicBool,
) -> Result<Vec<HarmonyCandidate>, String> {
    let start = settings.start_beat;
    let end = start + settings.length_beats;
    let mut events: Vec<_> = project
        .harmony
        .iter()
        .filter(|event| {
            intersects(
                event.start_beat,
                event.start_beat + event.length_beats,
                start,
                end,
            )
        })
        .collect();
    events.sort_by(|a, b| a.start_beat.total_cmp(&b.start_beat));
    if events.is_empty() {
        return Err(
            "Follow existing harmony needs chord labels covering the selected range".into(),
        );
    }
    if events.len() > MAX_CHORDS {
        return Err("Select a range containing at most 64 existing chords".into());
    }
    let mut cursor = start;
    for event in &events {
        event_data(event)?;
        if event.start_beat > cursor + EPS {
            return Err(format!(
                "Existing harmony has a gap at beat {:.2}. Add a chord or narrow the range",
                cursor
            ));
        }
        if event.start_beat < cursor - EPS && cursor > start + EPS {
            return Err(
                "Existing chord annotations overlap; resolve them before following harmony".into(),
            );
        }
        cursor = (event.start_beat + event.length_beats).min(end);
    }
    if cursor < end - EPS {
        return Err(format!(
            "Existing harmony ends before beat {:.2}; fill the gap or narrow the range",
            end
        ));
    }
    let mut result = Vec::new();
    for variant in 0..3 {
        let mut chords = Vec::new();
        for event in &events {
            cancelled(cancel)?;
            if event.locked {
                chords.push((*event).clone());
                continue;
            }
            let mut chord = event_data(event)?;
            // Explicit slash basses keep their pitch class in every voicing.
            if variant == 1 {
                for pitch in &mut chord.notes {
                    *pitch = pitch.checked_add(12).filter(|pitch| *pitch <= 127)
                        .ok_or("Existing voicing is too high for a lifted candidate; correct the chord voicing first")?;
                }
            }
            if variant == 2 && chord.notes.len() >= 2 {
                let pitch = chord.notes.remove(1).checked_add(12).filter(|pitch| *pitch <= 127)
                    .ok_or("Existing voicing is too high for a spread candidate; correct the chord voicing first")?;
                chord.notes.push(pitch);
                chord.notes.sort_unstable();
            }
            chord.roman = roman(chord.root, chord.quality, key);
            chord.explanation = format!(
                "{} follows the existing chord lane. Bass and chord identity stay fixed; candidate {} varies voicing only.",
                chord.name(),
                variant + 1
            );
            chord.seed = derive_seed(settings.seed, event.start_beat.to_bits(), variant as u64);
            chord.validate()?;
            chords.push(HarmonyEvent {
                id: Uuid::new_v4(),
                name: chord.name(),
                start_beat: event.start_beat.max(start),
                length_beats: (event.start_beat + event.length_beats).min(end)
                    - event.start_beat.max(start),
                locked: false,
                chord: Some(chord),
            });
        }
        let mut candidate=HarmonyCandidate{name:["A · Existing close","B · Existing lifted","C · Existing spread"][variant].into(),key:key.clone(),chords,score:0.0,compatibility:vec![],
            explanations:vec!["Existing chord identity and slash basses are followed exactly. Missing labels and gaps are never inferred.".into()]};
        score_with_layers(settings, &mut candidate, layers)?;
        result.push(candidate);
    }
    Ok(result)
}
pub fn generate(project: &Project, settings: &HarmonySettings) -> Result<HarmonyPreview, String> {
    generate_cancellable(project, settings, &AtomicBool::new(false))
}
pub fn generate_cancellable(
    project: &Project,
    settings: &HarmonySettings,
    cancel: &AtomicBool,
) -> Result<HarmonyPreview, String> {
    cancelled(cancel)?;
    project.validate()?;
    let settings = resolve_settings(project, settings)?;
    let (layers, mut warnings) = collect_layers(project, &settings, cancel)?;
    if settings.mode == HarmonyMode::Discover && layers.is_empty() {
        return Err("Discover harmony needs an analyzed pitched Idea take or explicitly selected MIDI reference in this range".into());
    }
    let modes: &[TonalMode] = if settings.auto_modal {
        TonalMode::ALL
    } else {
        &[TonalMode::Major, TonalMode::Minor]
    };
    let mut tonal_centers = Vec::new();
    for root in 0..12 {
        for &mode in modes {
            cancelled(cancel)?;
            let mut key = TonalCenter {
                root,
                mode,
                score: 0.0,
            };
            key.score = tonal_score(&key, &layers);
            tonal_centers.push(key);
        }
    }
    tonal_centers.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then(a.root.cmp(&b.root))
            .then((a.mode as u8).cmp(&(b.mode as u8)))
    });
    let mut manual = TonalCenter {
        root: settings.root,
        mode: settings.tonal_mode,
        score: 0.0,
    };
    manual.score = tonal_score(&manual, &layers);
    let key = if settings.mode == HarmonyMode::Discover && settings.auto_key {
        tonal_centers[0].clone()
    } else {
        manual
    };
    let locks = locked_events(project, &settings)?;
    let candidates = if settings.mode == HarmonyMode::FollowExisting {
        follow_existing(project, &settings, &key, &layers, cancel)?
    } else {
        let windows = slots(project, &settings, &locks)?;
        let mut result = Vec::new();
        for (variant, center) in tonal_centers.iter().take(3).enumerate() {
            let candidate_key = if settings.mode == HarmonyMode::Discover && settings.auto_key {
                center.clone()
            } else {
                key.clone()
            };
            result.push(build_candidate(
                &settings,
                candidate_key,
                &layers,
                &locks,
                &windows,
                variant,
                cancel,
            )?);
        }
        result
    };
    if locks.len() == candidates[0].chords.len() {
        warnings
            .push("Every chord in this range is locked; all candidates retain that harmony".into());
    }
    if layers.len() < 2 && settings.mode == HarmonyMode::Discover {
        warnings.push("One pitched layer leaves harmonic ambiguity. Add an analyzed bass or melody layer to constrain the suggestions.".into());
    }
    if layers.is_empty() {
        warnings.push("No Raw Idea/MIDI pitches were scored; these are key/style suggestions rather than harmony inferred from a recording.".into());
    }
    warnings.push("Compatibility and tonal-center scores measure heuristic fit, not a probability of musical correctness. Review the notes and labels before applying.".into());
    cancelled(cancel)?;
    let signature = input_signature(project, &settings);
    Ok(HarmonyPreview {
        signature,
        settings,
        tonal_centers,
        candidates,
        warnings,
    })
}

pub fn correct_chord(
    event: &mut HarmonyEvent,
    root: u8,
    quality: ChordQuality,
    key: &TonalCenter,
) -> Result<(), String> {
    if root >= 12 || key.root >= 12 {
        return Err("Chord and key roots must be pitch classes from 0 to 11".into());
    }
    let seed = event.chord.as_ref().map_or(0, |chord| chord.seed);
    let chord = ChordData {
        root,
        quality,
        notes: root_voicing(root, quality, 48),
        roman: roman(root, quality, key),
        explanation: format!(
            "User-corrected {} in {}. Every chord tone is retained in the MIDI voicing.",
            quality.name().to_lowercase(),
            key.name()
        ),
        seed,
    };
    chord.validate()?;
    event.name = chord.name();
    event.chord = Some(chord);
    Ok(())
}
pub fn transpose_candidate(candidate: &mut HarmonyCandidate, semitones: i8) -> Result<(), String> {
    if candidate.chords.iter().any(|event| event.locked) {
        return Err("Unlock retained chords before transposing the entire candidate; correct unlocked chords individually instead".into());
    }
    let mut next = candidate.clone();
    next.key.root = (i16::from(next.key.root) + i16::from(semitones)).rem_euclid(12) as u8;
    for event in &mut next.chords {
        let mut chord = event_data(event)?;
        chord.root = (i16::from(chord.root) + i16::from(semitones)).rem_euclid(12) as u8;
        chord.notes = chord
            .notes
            .iter()
            .map(|pitch| {
                let value = i16::from(*pitch) + i16::from(semitones);
                u8::try_from(value)
                    .ok()
                    .filter(|pitch| *pitch <= 127)
                    .ok_or("Transposition exceeds the MIDI range")
            })
            .collect::<Result<_, _>>()?;
        chord.roman = roman(chord.root, chord.quality, &next.key);
        chord.explanation = format!(
            "Transposed {} semitones: {} in {}",
            semitones,
            chord.roman,
            next.key.name()
        );
        chord.validate()?;
        event.name = chord.name();
        event.chord = Some(chord);
    }
    *candidate = next;
    Ok(())
}
pub fn rescore_candidate(
    project: &Project,
    settings: &HarmonySettings,
    candidate: &mut HarmonyCandidate,
) -> Result<(), String> {
    let settings = resolve_settings(project, settings)?;
    let (layers, _) = collect_layers(project, &settings, &AtomicBool::new(false))?;
    if candidate.key.root >= 12 {
        return Err("Invalid candidate key".into());
    }
    candidate.key.score = tonal_score(&candidate.key, &layers);
    score_with_layers(&settings, candidate, &layers)
}
fn check_candidate<'a>(
    project: &Project,
    preview: &'a HarmonyPreview,
    index: usize,
) -> Result<&'a HarmonyCandidate, String> {
    preview.settings.validate()?;
    if input_signature(project, &preview.settings) != preview.signature {
        return Err("Harmony preview is stale. Analyze again after changing sources, sections, chords or locks".into());
    }
    let candidate = preview
        .candidates
        .get(index)
        .ok_or("Select a harmony candidate")?;
    let start = preview.settings.start_beat;
    let end = start + preview.settings.length_beats;
    if candidate.key.root >= 12
        || candidate.chords.is_empty()
        || candidate.chords.len() > MAX_CHORDS
    {
        return Err("Invalid harmony candidate".into());
    }
    let locks = locked_events(project, &preview.settings)?;
    let mut cursor = start;
    let mut identifiers = HashSet::new();
    for event in &candidate.chords {
        event_data(event)?;
        if !identifiers.insert(event.id)
            || !event.start_beat.is_finite()
            || !event.length_beats.is_finite()
            || event.length_beats <= 0.0
        {
            return Err("Invalid chord event or duplicate identifier in the candidate".into());
        }
        let existing_lock = locks.iter().find(|lock| lock.id == event.id);
        if let Some(lock) = existing_lock {
            if serde_json::to_vec(lock).unwrap_or_default()
                != serde_json::to_vec(event).unwrap_or_default()
            {
                return Err(
                    "A locked chord was altered in the candidate; regenerate after unlocking it"
                        .into(),
                );
            }
        } else if event.locked
            || event.start_beat < start - EPS
            || event.start_beat + event.length_beats > end + EPS
        {
            return Err(
                "Candidate chord exceeds the regeneration range or introduces an unknown lock"
                    .into(),
            );
        }
        let a = event.start_beat.max(start);
        let b = (event.start_beat + event.length_beats).min(end);
        if (a - cursor).abs() > EPS || b <= a + EPS {
            return Err(
                "Candidate chords must cover the range exactly without gaps or overlaps".into(),
            );
        }
        cursor = b;
    }
    if (cursor - end).abs() > EPS
        || locks
            .iter()
            .any(|lock| !candidate.chords.iter().any(|event| event.id == lock.id))
    {
        return Err("Candidate is incomplete or is missing a locked chord".into());
    }
    Ok(candidate)
}
fn harmony_notes(
    candidate: &HarmonyCandidate,
    settings: &HarmonySettings,
) -> Result<Vec<Note>, String> {
    let start = settings.start_beat;
    let end = start + settings.length_beats;
    let mut notes = Vec::new();
    for event in &candidate.chords {
        let chord = event_data(event)?;
        let a = event.start_beat.max(start);
        let b = (event.start_beat + event.length_beats).min(end);
        if b <= a + EPS {
            continue;
        }
        for pitch in chord.notes {
            notes.push(Note {
                pitch,
                start_beat: a - start,
                length_beats: b - a,
                velocity: 0.75,
                string_position: None,
            });
        }
    }
    notes.sort_by(|a, b| {
        a.start_beat
            .total_cmp(&b.start_beat)
            .then(a.pitch.cmp(&b.pitch))
    });
    Ok(notes)
}
fn harmony_track(
    project: &Project,
    candidate: &HarmonyCandidate,
    settings: &HarmonySettings,
    audition: Option<Uuid>,
) -> Result<Track, String> {
    let mut track = Track::new(TrackKind::Midi);
    track.name = format!("Harmony · {}", candidate.name);
    track.role = Some("Harmony".into());
    track.generated_part = Some(crate::export::GeneratedPartKind::Harmony);
    if let Some(id) = audition {
        let source = project
            .find_track(id)
            .filter(|track| track.kind == TrackKind::Midi && track.has_pitched_instrument())
            .ok_or("Choose an existing MIDI track with a loaded instrument")?;
        track.plugin = source.plugin.clone();
        track.native_instrument = source.native_instrument.clone();
    }
    track.clips.push(Clip::midi(
        candidate.name.clone(),
        settings.start_beat,
        settings.length_beats,
        harmony_notes(candidate, settings)?,
    ));
    Ok(track)
}
/// Return a complete project to commit as one UI checkpoint. Source WAVs, old
/// MIDI, locked events and outside-range chord fragments remain intact.
pub fn apply_candidate(
    project: &Project,
    preview: &HarmonyPreview,
    index: usize,
    audition: Option<Uuid>,
) -> Result<(Project, Uuid), String> {
    project.validate()?;
    let candidate = check_candidate(project, preview, index)?;
    let settings = &preview.settings;
    let start = settings.start_beat;
    let end = start + settings.length_beats;
    let track = harmony_track(project, candidate, settings, audition)?;
    let target = track.id;
    let mut next = project.clone();
    let mut harmony = Vec::new();
    for event in &project.harmony {
        let original_end = event.start_beat + event.length_beats;
        if event.locked || !intersects(event.start_beat, original_end, start, end) {
            harmony.push(event.clone());
            continue;
        }
        if event.start_beat < start - EPS {
            let mut before = event.clone();
            before.length_beats = start - event.start_beat;
            harmony.push(before);
        }
        if original_end > end + EPS {
            let mut after = event.clone();
            if event.start_beat < start - EPS {
                after.id = Uuid::new_v4();
            }
            after.start_beat = end;
            after.length_beats = original_end - end;
            harmony.push(after);
        }
    }
    for event in &candidate.chords {
        if event.locked {
            continue;
        }
        let mut event = event.clone();
        event.id = Uuid::new_v4();
        harmony.push(event);
    }
    harmony.sort_by(|a, b| a.start_beat.total_cmp(&b.start_beat));
    next.harmony = harmony;
    next.harmony_generation = settings.clone();
    next.tracks.push(track);
    if settings.include_parts {
        let (layers, _) = collect_layers(project, settings, &AtomicBool::new(false))?;
        for layer in layers {
            let mut part = Track::new(TrackKind::Midi);
            part.name = format!("Interpreted · {}", layer.name);
            part.role = Some(layer.role);
            part.generated_part = Some(crate::export::GeneratedPartKind::Interpretation);
            part.plugin = audition
                .and_then(|id| project.find_track(id))
                .and_then(|track| track.plugin.clone());
            part.native_instrument = audition
                .and_then(|id| project.find_track(id))
                .and_then(|track| track.native_instrument.clone());
            let notes = layer
                .notes
                .iter()
                .map(|evidence| {
                    let mut note = evidence.original.clone();
                    note.start_beat = evidence.start - start;
                    note.length_beats = evidence.end - evidence.start;
                    note
                })
                .collect();
            let mut clip = Clip::midi(
                "Source-linked interpretation",
                start,
                settings.length_beats,
                notes,
            );
            clip.source_clip = Some(layer.source);
            part.clips.push(clip);
            next.tracks.push(part);
        }
    }
    next.validate()?;
    Ok((next, target))
}
/// Isolate audible chords while retaining all original track identities. The
/// renderer can keep live instrument instances and their unsaved editor state.
pub fn preview_project(
    project: &Project,
    preview: &HarmonyPreview,
    index: usize,
    audition: Option<Uuid>,
) -> Result<Project, String> {
    let candidate = check_candidate(project, preview, index)?;
    let audition =
        audition.ok_or("Load and choose a VST3 instrument on a MIDI track to listen to harmony")?;
    let track = harmony_track(project, candidate, &preview.settings, Some(audition))?;
    let mut isolated = project.clone();
    crate::routing::isolate_audition(&mut isolated, audition);
    for original in &mut isolated.tracks {
        original.solo = false;
        original.armed = false;
        original.monitor = false;
        original.muted = original.id != audition;
        if original.id == audition {
            original.clips = track.clips.clone();
            original.render_cache = None;
            original.idea_preview_owner = None;
        }
    }
    isolated.raw_ideas.clear();
    isolated.harmony = candidate.chords.clone();
    isolated.harmony_generation.source_ids.clear();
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
    use crate::ideas::{IdeaAnalysis, PhraseRange, PitchObservation};
    fn note(pitch: u8, start: f64, length: f64) -> Note {
        Note {
            pitch,
            start_beat: start,
            length_beats: length,
            velocity: 0.8,
            string_position: None,
        }
    }
    #[test]
    fn five_mode_scale_stacks_cover_every_root_and_preserve_legacy_degrees() {
        use ChordQuality::{Diminished, Major, Minor};
        let legacy = [
            (
                TonalMode::Major,
                [Major, Minor, Minor, Major, Major, Minor, Diminished],
            ),
            (
                TonalMode::Minor,
                [Minor, Diminished, Major, Minor, Minor, Major, Major],
            ),
        ];
        for (mode, expected) in legacy {
            for (degree, quality) in expected.into_iter().enumerate() {
                assert_eq!(diatonic_quality(mode, degree, false), quality);
            }
        }
        for &mode in TonalMode::ALL {
            for root in 0..12 {
                let scale: BTreeSet<_> = mode
                    .intervals()
                    .iter()
                    .map(|interval| (root + interval) % 12)
                    .collect();
                for degree in 0..7 {
                    let chord_root = degree_root(root, mode, degree);
                    for seventh in [false, true] {
                        let quality = diatonic_quality(mode, degree, seventh);
                        let actual: BTreeSet<_> = quality
                            .intervals()
                            .iter()
                            .map(|interval| (chord_root + interval) % 12)
                            .collect();
                        let expected: BTreeSet<_> = (0..if seventh { 4 } else { 3 })
                            .map(|third| degree_root(root, mode, degree + third * 2))
                            .collect();
                        assert_eq!(
                            actual, expected,
                            "{root} {mode:?} degree {degree} seventh {seventh}"
                        );
                        assert!(actual.is_subset(&scale));
                    }
                }
            }
        }
        assert_eq!(tonic_quality(TonalMode::Dorian, false), ChordQuality::Minor);
        assert_eq!(tonic_quality(TonalMode::Dorian, true), ChordQuality::Minor7);
        assert_eq!(
            tonic_quality(TonalMode::Mixolydian, true),
            ChordQuality::Dominant7
        );
        assert_eq!(
            diatonic_quality(TonalMode::Lydian, 3, false),
            ChordQuality::Diminished
        );
        assert_eq!(
            diatonic_quality(TonalMode::Lydian, 3, true),
            ChordQuality::HalfDiminished7
        );
    }
    #[test]
    fn manual_modal_extensions_stay_in_scale_and_use_truthful_roman_degrees() {
        for mode in [TonalMode::Dorian, TonalMode::Mixolydian, TonalMode::Lydian] {
            for root in 0..12 {
                let key = TonalCenter {
                    root,
                    mode,
                    score: 0.0,
                };
                for &genre in HarmonyGenre::ALL {
                    for complexity in [0.0, 0.4, 0.8, 1.0] {
                        let settings = HarmonySettings {
                            genre,
                            complexity,
                            tonal_mode: mode,
                            root,
                            ..Default::default()
                        };
                        for degree in 0..7 {
                            for variant in 0..3 {
                                let quality = extended(
                                    diatonic_quality(mode, degree, false),
                                    degree,
                                    &settings,
                                    degree,
                                    variant,
                                    mode,
                                );
                                let chord_root = degree_root(root, mode, degree);
                                assert!(
                                    quality.intervals().iter().all(|interval| scale_contains(
                                        &key,
                                        (chord_root + interval) % 12
                                    )),
                                    "{root} {mode:?} {degree} {quality:?}"
                                );
                                let label = roman(chord_root, quality, &key);
                                let expected = degree_roman(mode, degree);
                                assert!(label.to_uppercase().starts_with(&expected.to_uppercase()));
                            }
                        }
                    }
                }
            }
        }
        let lydian = TonalCenter {
            root: 0,
            mode: TonalMode::Lydian,
            score: 0.0,
        };
        assert_eq!(roman(6, ChordQuality::Diminished, &lydian), "#iv°");
        let dorian = TonalCenter {
            mode: TonalMode::Dorian,
            ..lydian.clone()
        };
        assert_eq!(roman(9, ChordQuality::Minor, &dorian), "vi");
        let mixolydian = TonalCenter {
            mode: TonalMode::Mixolydian,
            ..lydian
        };
        assert_eq!(roman(10, ChordQuality::Major, &mixolydian), "bVII");
    }
    #[test]
    fn modal_manual_generation_does_not_expand_automatic_key_discovery() {
        let mut project = Project::new();
        add_idea(
            &mut project,
            "Melody",
            0.0,
            8.0,
            vec![note(62, 0.0, 4.0), note(65, 4.0, 4.0)],
        );
        for mode in [TonalMode::Dorian, TonalMode::Mixolydian, TonalMode::Lydian] {
            let settings = HarmonySettings {
                mode: HarmonyMode::Generate,
                tonal_mode: mode,
                root: 2,
                auto_key: false,
                length_beats: 8.0,
                ..Default::default()
            };
            let preview = generate(&project, &settings).unwrap();
            assert_eq!(preview.candidates.len(), 3);
            assert!(
                preview
                    .candidates
                    .iter()
                    .all(|candidate| candidate.key.mode == mode && candidate.key.root == 2)
            );
            let automatic = generate(
                &project,
                &HarmonySettings {
                    mode: HarmonyMode::Discover,
                    auto_key: true,
                    ..settings
                },
            )
            .unwrap();
            assert_eq!(automatic.tonal_centers.len(), 24);
            assert!(
                automatic
                    .tonal_centers
                    .iter()
                    .all(|key| matches!(key.mode, TonalMode::Major | TonalMode::Minor))
            );
            assert!(automatic.candidates.iter().all(|candidate| matches!(
                candidate.key.mode,
                TonalMode::Major | TonalMode::Minor
            )));
        }
    }

    #[test]
    fn auto_modal_detects_dorian_mixolydian_and_lydian_centers_while_preserving_default_24() {
        let project_dorian = {
            let mut p = Project::new();
            let melody = p.add_track(TrackKind::Midi);
            // D Dorian: strong D bass/tonic anchor + F (b3) + C (b7) + B (natural 6th!)
            p.find_track_mut(melody).unwrap().clips.push(Clip::midi(
                "D Dorian",
                0.0,
                8.0,
                vec![
                    Note {
                        pitch: 50,
                        start_beat: 0.0,
                        length_beats: 2.0,
                        velocity: 0.9,
                        string_position: None,
                    },
                    note(62, 0.0, 1.0),
                    note(65, 1.0, 1.0),
                    note(71, 2.0, 2.0), // B4: characteristic natural 6th above D!
                    note(69, 4.0, 1.0),
                    note(72, 5.0, 1.0),
                    note(62, 6.0, 2.0),
                ],
            ));
            let clip_id = p.find_track(melody).unwrap().clips[0].id;
            (p, clip_id)
        };
        let (p, clip_id) = project_dorian;
        let preview = generate(
            &p,
            &HarmonySettings {
                mode: HarmonyMode::Discover,
                source_ids: vec![clip_id],
                auto_key: true,
                auto_modal: true,
                length_beats: 8.0,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(preview.tonal_centers.len(), 60);
        assert_eq!(preview.tonal_centers[0].root, 2);
        assert_eq!(preview.tonal_centers[0].mode, TonalMode::Dorian);

        // Mixolydian: G tonic + B + F natural (b7)
        let mut p_mixo = Project::new();
        let mixo_track = p_mixo.add_track(TrackKind::Midi);
        p_mixo.find_track_mut(mixo_track).unwrap().clips.push(Clip::midi(
            "G Mixo",
            0.0,
            8.0,
            vec![
                note(43, 0.0, 2.0), // G2 tonic anchor
                note(67, 0.0, 1.0),
                note(71, 1.0, 1.0),
                note(77, 2.0, 2.0), // F5: Mixolydian b7 above G!
                note(74, 4.0, 2.0),
                note(67, 6.0, 2.0),
            ],
        ));
        let mixo_id = p_mixo.find_track(mixo_track).unwrap().clips[0].id;
        let mixo_preview = generate(
            &p_mixo,
            &HarmonySettings {
                mode: HarmonyMode::Discover,
                source_ids: vec![mixo_id],
                auto_key: true,
                auto_modal: true,
                length_beats: 8.0,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(mixo_preview.tonal_centers[0].root, 7);
        assert_eq!(mixo_preview.tonal_centers[0].mode, TonalMode::Mixolydian);

        // Lydian: F tonic + A + B natural (#4)
        let mut p_lyd = Project::new();
        let lyd_track = p_lyd.add_track(TrackKind::Midi);
        p_lyd.find_track_mut(lyd_track).unwrap().clips.push(Clip::midi(
            "F Lydian",
            0.0,
            8.0,
            vec![
                note(41, 0.0, 2.0), // F2 tonic anchor
                note(65, 0.0, 1.0),
                note(69, 1.0, 1.0),
                note(71, 2.0, 2.0), // B4: Lydian #4 above F!
                note(72, 4.0, 2.0),
                note(65, 6.0, 2.0),
            ],
        ));
        let lyd_id = p_lyd.find_track(lyd_track).unwrap().clips[0].id;
        let lyd_preview = generate(
            &p_lyd,
            &HarmonySettings {
                mode: HarmonyMode::Discover,
                source_ids: vec![lyd_id],
                auto_key: true,
                auto_modal: true,
                length_beats: 8.0,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(lyd_preview.tonal_centers[0].root, 5);
        assert_eq!(lyd_preview.tonal_centers[0].mode, TonalMode::Lydian);
    }
    #[test]
    fn math_rock_generation_follows_real_edges_and_reproducible_style_voicings() {
        use crate::chord_map::{
            ChordId, GraphOptions, MapStyle, build_graph, voice_chord_for_style,
        };
        let project = Project::new();
        let original = serde_json::to_vec(&project).unwrap();
        for &mode in TonalMode::ALL {
            let settings = HarmonySettings {
                genre: HarmonyGenre::JapaneseMathRock,
                tonal_mode: mode,
                auto_key: false,
                creativity: 1.0,
                complexity: 0.8,
                length_beats: 32.0,
                seed: 562_190,
                ..Default::default()
            };
            let first = generate(&project, &settings).unwrap();
            assert_eq!(
                music(&first),
                music(&generate(&project, &settings).unwrap())
            );
            assert_ne!(
                music(&first),
                music(
                    &generate(
                        &project,
                        &HarmonySettings {
                            seed: settings.seed + 1,
                            ..settings.clone()
                        }
                    )
                    .unwrap()
                )
            );
            let graph = build_graph(GraphOptions {
                key_root: settings.root,
                mode,
                chromatic: true,
                borrowed: true,
                secondary_dominants: true,
                sevenths: true,
                style: MapStyle::JapaneseMathRock,
                selected: None,
            });
            for candidate in &first.candidates {
                let mut preceding: Option<&ChordData> = None;
                for event in &candidate.chords {
                    let data = event.chord.as_ref().unwrap();
                    let id = ChordId::new(data.root, data.quality);
                    assert!(graph.node(id).is_some());
                    if let Some(previous) = preceding {
                        let from = ChordId::new(previous.root, previous.quality);
                        assert!(
                            graph.edge(from, id).is_some(),
                            "Unexplained branch {from:?} -> {id:?}"
                        );
                    }
                    assert_eq!(
                        data.notes,
                        voice_chord_for_style(
                            id,
                            preceding.map_or(&[], |chord| chord.notes.as_slice()),
                            MapStyle::JapaneseMathRock
                        )
                    );
                    preceding = Some(data);
                }
            }
        }
        assert_eq!(original, serde_json::to_vec(&project).unwrap());
    }
    #[test]
    fn math_rock_retains_opaque_locked_chords_and_restarts_from_their_actual_notes() {
        use crate::chord_map::{ChordId, GraphOptions, MapStyle, build_graph};
        let mut project = Project::new();
        project.harmony.push(manual("F#dim7", 8.0, 4.0, true));
        let snapshot = serde_json::to_vec(&project).unwrap();
        let settings = HarmonySettings {
            genre: HarmonyGenre::JapaneseMathRock,
            creativity: 1.0,
            complexity: 0.8,
            auto_key: false,
            length_beats: 20.0,
            ..Default::default()
        };
        let preview = generate(&project, &settings).unwrap();
        let anchor = ChordId::new(6, ChordQuality::Diminished7);
        let graph = build_graph(GraphOptions {
            style: MapStyle::JapaneseMathRock,
            chromatic: true,
            selected: Some(anchor),
            ..Default::default()
        });
        for (index, candidate) in preview.candidates.iter().enumerate() {
            let retained = candidate.chords.iter().find(|event| event.locked).unwrap();
            assert_eq!(
                serde_json::to_vec(retained).unwrap(),
                serde_json::to_vec(&project.harmony[0]).unwrap()
            );
            let after = candidate
                .chords
                .iter()
                .find(|event| event.start_beat == 12.0)
                .unwrap()
                .chord
                .as_ref()
                .unwrap();
            assert!(
                graph
                    .edge(anchor, ChordId::new(after.root, after.quality))
                    .is_some()
            );
            apply_candidate(&project, &preview, index, None).unwrap();
        }
        assert_eq!(snapshot, serde_json::to_vec(&project).unwrap());
    }
    #[test]
    fn modal_enums_roundtrip_without_changing_legacy_project_defaults() {
        assert_eq!(
            serde_json::from_str::<TonalMode>("\"Major\"").unwrap(),
            TonalMode::Major
        );
        assert_eq!(
            serde_json::from_str::<TonalMode>("\"Minor\"").unwrap(),
            TonalMode::Minor
        );
        assert_eq!(HarmonySettings::default().tonal_mode, TonalMode::Major);
        assert_eq!(
            serde_json::from_str::<HarmonySettings>("{}").unwrap().genre,
            HarmonyGenre::PostRock
        );
        for &mode in TonalMode::ALL {
            let settings = HarmonySettings {
                tonal_mode: mode,
                genre: HarmonyGenre::JapaneseMathRock,
                auto_key: false,
                ..Default::default()
            };
            assert_eq!(
                settings,
                serde_json::from_slice::<HarmonySettings>(&serde_json::to_vec(&settings).unwrap())
                    .unwrap()
            );
        }
    }
    #[test]
    fn silenced_interpretations_and_zero_velocity_midi_do_not_invent_pitch_evidence() {
        let mut project = Project::new();
        let source = add_idea(&mut project, "Melody", 0.0, 4.0, vec![note(60, 0.0, 4.0)]);
        project
            .raw_idea_mut(source)
            .unwrap()
            .analysis
            .as_mut()
            .unwrap()
            .notes[0]
            .velocity = 0.0;
        let settings = HarmonySettings {
            mode: HarmonyMode::Discover,
            length_beats: 4.0,
            ..Default::default()
        };
        assert!(generate(&project, &settings).is_err());
        let track = project.add_track(TrackKind::Midi);
        let mut silent = note(67, 0.0, 4.0);
        silent.velocity = 0.0;
        let clip = Clip::midi("Silent MIDI reference", 0.0, 4.0, vec![silent]);
        let id = clip.id;
        project.find_track_mut(track).unwrap().clips.push(clip);
        let error = generate(
            &project,
            &HarmonySettings {
                source_ids: vec![id],
                ..settings
            },
        )
        .unwrap_err();
        assert!(error.contains("no MIDI pitches"));
    }
    fn add_idea(
        project: &mut Project,
        role: &str,
        start: f64,
        length: f64,
        notes: Vec<Note>,
    ) -> Uuid {
        let mut track = Track::new(TrackKind::Idea);
        track.role = Some(role.into());
        track.name = role.into();
        let clip = Clip {
            id: Uuid::new_v4(),
            name: format!("{role} take"),
            start_beat: start,
            length_beats: length,
            source_offset_beats: 0.0,
            locked: false,
            source_clip: None,
            audio_edit: Default::default(),
            warp_source: None,
            midi_controls: Vec::new(),
            content: ClipContent::Audio {
                path: "immutable.wav".into(),
                peaks: vec![0.5],
                source_duration_seconds: length * 0.5,
            },
        };
        let id = clip.id;
        track.clips.push(clip.clone());
        project.tracks.push(track);
        let signature = source_signature(project, &clip, role);
        project.ensure_raw_idea(id).analysis = Some(IdeaAnalysis {
            signature,
            detector_version: DETECTOR_VERSION,
            source_length_beats: length,
            role: role.into(),
            raw_notes: notes.clone(),
            notes: notes.clone(),
            observations: notes
                .iter()
                .map(|_| PitchObservation {
                    frequency_hz: 220.0,
                    confidence: 0.9,
                })
                .collect(),
            phrases: vec![PhraseRange {
                start_beat: 0.0,
                end_beat: length,
            }],
            confidence: 0.9,
            warnings: vec![],
        });
        id
    }
    fn manual(name: &str, start: f64, length: f64, locked: bool) -> HarmonyEvent {
        HarmonyEvent {
            id: Uuid::new_v4(),
            name: name.into(),
            start_beat: start,
            length_beats: length,
            locked,
            chord: None,
        }
    }
    type MusicalEvent = (f64, f64, String, Vec<u8>);
    fn music(preview: &HarmonyPreview) -> Vec<Vec<MusicalEvent>> {
        preview
            .candidates
            .iter()
            .map(|candidate| {
                candidate
                    .chords
                    .iter()
                    .map(|event| {
                        (
                            event.start_beat,
                            event.length_beats,
                            event.name.clone(),
                            event_data(event).unwrap().notes,
                        )
                    })
                    .collect()
            })
            .collect()
    }
    #[test]
    fn blank_project_generates_deterministic_distinct_original_midi() {
        let project = Project::new();
        let settings = HarmonySettings::default();
        let first = generate(&project, &settings).unwrap();
        let second = generate(&project, &settings).unwrap();
        assert_eq!(music(&first), music(&second));
        assert_eq!(first.candidates.len(), 3);
        assert_ne!(music(&first)[0], music(&first)[1]);
        assert_ne!(music(&first)[1], music(&first)[2]);
        let varied = generate(
            &project,
            &HarmonySettings {
                seed: settings.seed + 1,
                ..settings
            },
        )
        .unwrap();
        assert_ne!(music(&first), music(&varied));
        let (committed, track) = apply_candidate(&project, &first, 0, None).unwrap();
        assert_eq!(committed.harmony.len(), 4);
        assert!(matches!(
            committed.find_track(track).unwrap().clips[0].content,
            ClipContent::Midi { .. }
        ));
    }
    #[test]
    fn discovery_aligns_clip_local_notes_and_duration_not_note_count() {
        let mut project = Project::new();
        add_idea(
            &mut project,
            "Melody",
            8.0,
            8.0,
            vec![note(64, 0.0, 4.0), note(67, 4.0, 4.0)],
        );
        add_idea(
            &mut project,
            "Bass",
            8.0,
            8.0,
            vec![note(48, 0.0, 4.0), note(43, 4.0, 4.0)],
        );
        let settings = HarmonySettings {
            mode: HarmonyMode::Discover,
            start_beat: 8.0,
            length_beats: 8.0,
            ..Default::default()
        };
        let preview = generate(&project, &settings).unwrap();
        assert_eq!(preview.tonal_centers.len(), 24);
        assert_eq!(preview.candidates[0].compatibility.len(), 2);
        assert!(
            preview
                .candidates
                .iter()
                .all(|candidate| candidate.chords[0].start_beat == 8.0)
        );
        let mut layer = Layer {
            source: Uuid::new_v4(),
            track: Uuid::new_v4(),
            name: "evidence".into(),
            role: "Melody".into(),
            kind: IdeaRole::GenericMelody,
            notes: vec![],
            warnings: vec![],
        };
        layer.notes.push(EvidenceNote {
            pitch: 60,
            start: 0.0,
            end: 8.0,
            weight: 1.0,
            original: note(60, 0.0, 8.0),
        });
        for i in 0..20 {
            layer.notes.push(EvidenceNote {
                pitch: 61,
                start: f64::from(i) * 0.01,
                end: f64::from(i) * 0.01 + 0.01,
                weight: 1.0,
                original: note(61, 0.0, 0.01),
            });
        }
        assert!(
            tonal_score(
                &TonalCenter {
                    root: 0,
                    mode: TonalMode::Major,
                    score: 0.0
                },
                &[layer]
            ) > 0.9,
            "short notes must not outweigh a sustained tonic"
        );
    }
    #[test]
    fn bass_third_is_compatible_without_being_assumed_root() {
        let layer = Layer {
            source: Uuid::new_v4(),
            track: Uuid::new_v4(),
            name: "bass".into(),
            role: "Bass".into(),
            kind: IdeaRole::Bass,
            notes: vec![EvidenceNote {
                pitch: 40,
                start: 0.0,
                end: 4.0,
                weight: 1.0,
                original: note(40, 0.0, 4.0),
            }],
            warnings: vec![],
        };
        assert_eq!(
            chord_fit(&parse_chord("C").unwrap(), 0.0, 4.0, &[layer]),
            1.0
        );
    }
    #[test]
    fn corrections_and_locks_are_evidence_without_mutating_raw_recordings() {
        let mut project = Project::new();
        let source = add_idea(&mut project, "Melody", 0.0, 4.0, vec![note(61, 0.0, 4.0)]);
        let idea = project.raw_idea_mut(source).unwrap();
        idea.analysis.as_mut().unwrap().notes[0].pitch = 60;
        idea.settings.lock_pitch = true;
        let settings = HarmonySettings {
            mode: HarmonyMode::Discover,
            length_beats: 4.0,
            ..Default::default()
        };
        let (layers, _) = collect_layers(&project, &settings, &AtomicBool::new(false)).unwrap();
        assert_eq!(layers[0].notes[0].pitch, 60);
        assert!(!layers[0].warnings.is_empty());
        let before = serde_json::to_vec(&project.raw_ideas).unwrap();
        generate(&project, &settings).unwrap();
        assert_eq!(before, serde_json::to_vec(&project.raw_ideas).unwrap());
    }
    #[test]
    fn stale_source_missing_selection_and_cancel_are_actionable_errors() {
        let mut project = Project::new();
        let id = add_idea(&mut project, "Melody", 0.0, 4.0, vec![note(60, 0.0, 4.0)]);
        let settings = HarmonySettings {
            mode: HarmonyMode::Discover,
            length_beats: 4.0,
            source_ids: vec![id],
            ..Default::default()
        };
        assert!(
            generate_cancellable(&project, &settings, &AtomicBool::new(true))
                .unwrap_err()
                .contains("cancelled")
        );
        project.find_clip_mut(id).unwrap().start_beat = 0.25;
        assert!(generate(&project, &settings).unwrap_err().contains("stale"));
        assert!(
            generate(
                &project,
                &HarmonySettings {
                    source_ids: vec![Uuid::new_v4()],
                    ..settings
                }
            )
            .unwrap_err()
            .contains("missing")
        );
    }
    #[test]
    fn signature_tracks_music_and_locks_but_ignores_mix_and_unrelated_midi() {
        let mut project = Project::new();
        let id = add_idea(&mut project, "Melody", 0.0, 4.0, vec![note(60, 0.0, 4.0)]);
        let settings = HarmonySettings {
            length_beats: 4.0,
            ..Default::default()
        };
        let signature = input_signature(&project, &settings);
        project.master_gain = 0.8;
        project.tracks[0].gain = 0.3;
        project.add_track(TrackKind::Midi);
        assert_eq!(signature, input_signature(&project, &settings));
        project.raw_idea_mut(id).unwrap().settings.lock_pitch = true;
        assert_ne!(signature, input_signature(&project, &settings));
    }
    #[test]
    fn parse_accidentals_extensions_and_slash_bass_without_fabrication() {
        for label in [
            "Dmaj9", "F#m7", "Bbmaj7", "A/C#", "Eb/G", "G5", "Bø7", "Cdim7", "F6", "Am6",
        ] {
            parse_chord(label).unwrap().validate().unwrap();
        }
        let a = parse_chord("A/C#").unwrap();
        assert_eq!(a.root, 9);
        assert_eq!(a.notes[0] % 12, 1);
        assert!(parse_chord("mysterious pad").is_err());
        assert!(parse_chord("Caug13").is_err());
        assert!(parse_chord("C/F#").is_err());
    }
    #[test]
    fn follow_existing_rejects_unknown_labels_gaps_and_overlaps() {
        let mut project = Project::new();
        let settings = HarmonySettings {
            mode: HarmonyMode::FollowExisting,
            length_beats: 8.0,
            ..Default::default()
        };
        project.harmony = vec![
            manual("Dmaj7", 0.0, 4.0, false),
            manual("A/C#", 4.0, 4.0, false),
        ];
        let preview = generate(&project, &settings).unwrap();
        assert_eq!(preview.candidates.len(), 3);
        assert!(
            preview
                .candidates
                .iter()
                .all(|candidate| event_data(&candidate.chords[1]).unwrap().notes[0] % 12 == 1)
        );
        project.harmony[1].start_beat = 4.5;
        assert!(generate(&project, &settings).unwrap_err().contains("gap"));
        project.harmony[1].start_beat = 3.5;
        assert!(
            generate(&project, &settings)
                .unwrap_err()
                .contains("overlap")
        );
        project.harmony[1].start_beat = 4.0;
        project.harmony[1].name = "Unlabeled riff".into();
        assert!(generate(&project, &settings).is_err());
    }
    #[test]
    fn locks_keep_identifiers_and_crossing_range_geometry() {
        let mut project = Project::new();
        let lock = manual("Dm7", 2.0, 4.0, true);
        let bytes = serde_json::to_vec(&lock).unwrap();
        project.harmony.push(lock.clone());
        let settings = HarmonySettings {
            start_beat: 4.0,
            length_beats: 8.0,
            ..Default::default()
        };
        let preview = generate(&project, &settings).unwrap();
        for candidate in &preview.candidates {
            assert_eq!(
                bytes,
                serde_json::to_vec(
                    candidate
                        .chords
                        .iter()
                        .find(|event| event.id == lock.id)
                        .unwrap()
                )
                .unwrap()
            );
        }
        let (next, _) = apply_candidate(&project, &preview, 0, None).unwrap();
        assert_eq!(
            bytes,
            serde_json::to_vec(
                next.harmony
                    .iter()
                    .find(|event| event.id == lock.id)
                    .unwrap()
            )
            .unwrap()
        );
        project.harmony[0].name = "Heavy riff".into();
        assert!(
            generate(&project, &settings)
                .unwrap_err()
                .contains("Locked chord")
        );
    }
    #[test]
    fn partial_apply_splits_straddlers_preserving_audio_and_edited_midi() {
        let mut project = Project::new();
        add_idea(&mut project, "Melody", 0.0, 16.0, vec![note(60, 0.0, 16.0)]);
        let id = project.add_track(TrackKind::Midi);
        project.find_track_mut(id).unwrap().clips.push(Clip::midi(
            "Edited",
            0.0,
            16.0,
            vec![note(72, 2.0, 1.0)],
        ));
        let tracks = serde_json::to_vec(&project.tracks).unwrap();
        let original = manual("C", 0.0, 16.0, false);
        project.harmony.push(original.clone());
        let preview = generate(
            &project,
            &HarmonySettings {
                start_beat: 4.0,
                length_beats: 4.0,
                ..Default::default()
            },
        )
        .unwrap();
        let (next, _) = apply_candidate(&project, &preview, 0, None).unwrap();
        assert_eq!(
            tracks,
            serde_json::to_vec(&next.tracks[..project.tracks.len()]).unwrap()
        );
        let before = next
            .harmony
            .iter()
            .find(|event| event.start_beat == 0.0)
            .unwrap();
        assert_eq!(before.id, original.id);
        assert_eq!(before.length_beats, 4.0);
        let after = next
            .harmony
            .iter()
            .find(|event| event.start_beat == 8.0)
            .unwrap();
        assert_eq!(after.length_beats, 8.0);
        assert_ne!(before.id, after.id);
        next.validate().unwrap();
    }
    #[test]
    fn optional_parts_clip_real_notes_and_keep_source_provenance() {
        let mut project = Project::new();
        let source = add_idea(&mut project, "Bass", 2.0, 8.0, vec![note(40, 0.0, 8.0)]);
        let preview = generate(
            &project,
            &HarmonySettings {
                start_beat: 4.0,
                length_beats: 4.0,
                include_parts: true,
                ..Default::default()
            },
        )
        .unwrap();
        let (next, _) = apply_candidate(&project, &preview, 0, None).unwrap();
        let part = next.tracks.last().unwrap();
        assert_eq!(part.clips[0].source_clip, Some(source));
        let ClipContent::Midi { notes } = &part.clips[0].content else {
            panic!()
        };
        assert_eq!(notes[0].pitch, 40);
        assert_eq!(notes[0].start_beat, 0.0);
        assert_eq!(notes[0].length_beats, 4.0);
    }
    #[test]
    fn correction_transposition_rescore_keep_typed_metadata_consistent() {
        let project = Project::new();
        let preview = generate(&project, &HarmonySettings::default()).unwrap();
        let mut candidate = preview.candidates[0].clone();
        correct_chord(
            &mut candidate.chords[0],
            9,
            ChordQuality::Minor7,
            &candidate.key,
        )
        .unwrap();
        assert_eq!(candidate.chords[0].name, "Am7");
        transpose_candidate(&mut candidate, 2).unwrap();
        assert_eq!(candidate.chords[0].name, "Bm7");
        assert_eq!(candidate.key.root, 2);
        rescore_candidate(&project, &preview.settings, &mut candidate).unwrap();
        for event in candidate.chords {
            assert_eq!(event.name, event.chord.as_ref().unwrap().name());
            event.chord.unwrap().validate().unwrap();
        }
    }
    #[test]
    fn commit_rejects_stale_preview_and_mutated_locks_atomically() {
        let mut project = Project::new();
        project.harmony.push(manual("C", 0.0, 4.0, true));
        let mut preview = generate(&project, &HarmonySettings::default()).unwrap();
        preview.candidates[0].chords[0].name = "G".into();
        assert!(
            apply_candidate(&project, &preview, 0, None)
                .unwrap_err()
                .contains("locked")
        );
        let preview = generate(&project, &HarmonySettings::default()).unwrap();
        project.harmony[0].locked = false;
        assert!(
            apply_candidate(&project, &preview, 0, None)
                .unwrap_err()
                .contains("stale")
        );
    }
    #[test]
    fn settings_chords_and_bounds_validate_after_serde_round_trip() {
        let settings: HarmonySettings = serde_json::from_str("{}").unwrap();
        assert_eq!(settings, HarmonySettings::default());
        let project = Project::new();
        let preview = generate(&project, &settings).unwrap();
        let chord = preview.candidates[0].chords[0].chord.clone().unwrap();
        let restored: ChordData =
            serde_json::from_slice(&serde_json::to_vec(&chord).unwrap()).unwrap();
        restored.validate().unwrap();
        assert_eq!(restored, chord);
        assert!(
            HarmonySettings {
                creativity: f32::NAN,
                ..Default::default()
            }
            .validate()
            .is_err()
        );
        assert!(
            generate(
                &project,
                &HarmonySettings {
                    length_beats: 4096.0,
                    ..Default::default()
                }
            )
            .is_err()
        );
        let mut invalid = chord;
        invalid.notes.push(61);
        assert!(invalid.validate().is_err());
    }
    #[test]
    fn section_selection_controls_exact_span_and_preview_staleness() {
        let mut project = Project::new();
        let section = crate::model::SongSection {
            id: Uuid::new_v4(),
            name: "Chorus".into(),
            start_beat: 12.0,
            length_beats: 7.0,
            locked: false,
            design: Default::default(),
        };
        let id = section.id;
        project.sections.push(section);
        let preview = generate(
            &project,
            &HarmonySettings {
                section: Some(id),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(preview.settings.start_beat, 12.0);
        assert_eq!(preview.settings.length_beats, 7.0);
        let last = preview.candidates[0].chords.last().unwrap();
        assert_eq!(last.start_beat + last.length_beats, 19.0);
        project.sections[0].length_beats = 8.0;
        assert!(
            apply_candidate(&project, &preview, 0, None)
                .unwrap_err()
                .contains("stale")
        );
    }
    #[test]
    fn normal_midi_requires_explicit_selection_and_obeys_source_trim() {
        let mut project = Project::new();
        let track = project.add_track(TrackKind::Midi);
        let mut clip = Clip::midi("Edited reference", 8.0, 4.0, vec![note(64, 2.0, 8.0)]);
        clip.source_offset_beats = 3.0;
        let source = clip.id;
        project.find_track_mut(track).unwrap().clips.push(clip);
        let settings = HarmonySettings {
            mode: HarmonyMode::Discover,
            start_beat: 8.0,
            length_beats: 4.0,
            ..Default::default()
        };
        assert!(generate(&project, &settings).is_err());
        let settings = HarmonySettings {
            source_ids: vec![source],
            ..settings
        };
        let preview = generate(&project, &settings).unwrap();
        assert_eq!(preview.candidates[0].compatibility[0].notes, 1);
        let signature = preview.signature;
        let ClipContent::Midi { notes } = &mut project.find_clip_mut(source).unwrap().content
        else {
            panic!()
        };
        notes[0].pitch = 65;
        assert_ne!(signature, input_signature(&project, &settings));
    }
    #[test]
    fn every_style_and_key_produces_complete_valid_voicings_in_nonfour_meter() {
        let mut project = Project::new();
        project.time_signature = [7, 8];
        for &genre in HarmonyGenre::ALL {
            for root in 0..12 {
                for &mode in TonalMode::ALL {
                    let settings = HarmonySettings {
                        genre,
                        root,
                        tonal_mode: mode,
                        length_beats: 10.5,
                        complexity: 1.0,
                        ..Default::default()
                    };
                    let preview = generate(&project, &settings).unwrap();
                    for candidate in &preview.candidates {
                        for event in &candidate.chords {
                            event.chord.as_ref().unwrap().validate().unwrap();
                        }
                        let last = candidate.chords.last().unwrap();
                        assert_eq!(last.start_beat + last.length_beats, 10.5);
                    }
                }
            }
        }
        assert!(
            HarmonySettings {
                start_beat: 1e20,
                length_beats: 4096.0,
                ..Default::default()
            }
            .validate()
            .is_err()
        );
    }
    #[test]
    fn one_chord_metal_and_single_reference_still_offer_distinct_voicings() {
        let project = Project::new();
        let settings = HarmonySettings {
            genre: HarmonyGenre::ModernMetal,
            length_beats: 4.0,
            complexity: 0.0,
            creativity: 0.0,
            ..Default::default()
        };
        let preview = generate(&project, &settings).unwrap();
        let output = music(&preview);
        assert_ne!(output[0], output[1]);
        assert_ne!(output[0], output[2]);
        assert_ne!(output[1], output[2]);
        let mut project = Project::new();
        add_idea(&mut project, "Bass", 0.0, 4.0, vec![note(36, 0.0, 4.0)]);
        let preview = generate(
            &project,
            &HarmonySettings {
                mode: HarmonyMode::Discover,
                ..settings
            },
        )
        .unwrap();
        let output = music(&preview);
        assert_ne!(output[0], output[1]);
        assert_ne!(output[0], output[2]);
        assert_ne!(output[1], output[2]);
    }
    #[test]
    fn chord_audition_uses_dedicated_idea_preview_without_promoting_the_saved_track() {
        let mut project = Project::new();
        add_idea(&mut project, "Bass", 0.0, 16.0, vec![note(40, 0.0, 16.0)]);
        let owner = project.tracks[0].id;
        let target = project.add_track(TrackKind::Midi);
        let track = project.find_track_mut(target).unwrap();
        track.plugin = Some(crate::model::PluginRef {
            path: "bbc.vst3".into(),
            class_id: "56535453616E746262632073796D7068".into(),
            name: "BBC Piano".into(),
            state: vec![1, 2, 3],
            parameters: Default::default(),
        });
        track.idea_preview_owner = Some(owner);
        project.validate().unwrap();
        let before = serde_json::to_vec(&project).unwrap();
        let preview = generate(&project, &HarmonySettings::default()).unwrap();
        let isolated = preview_project(&project, &preview, 0, Some(target)).unwrap();
        isolated.validate().unwrap();
        let audition = isolated.find_track(target).unwrap();
        assert!(audition.idea_preview_owner.is_none());
        assert!(!audition.clips[0].effective_notes().is_empty());
        assert_eq!(audition.plugin.as_ref().unwrap().state, vec![1, 2, 3]);
        assert_eq!(serde_json::to_vec(&project).unwrap(), before);
    }

    #[test]
    fn audition_isolates_chords_without_discarding_live_track_identities() {
        let mut project = Project::new();
        add_idea(&mut project, "Bass", 0.0, 16.0, vec![note(40, 0.0, 16.0)]);
        let target = project.add_track(TrackKind::Midi);
        project.find_track_mut(target).unwrap().plugin = Some(crate::model::PluginRef {
            path: "test.vst3".into(),
            class_id: "00000000000000000000000000000001".into(),
            name: "Chosen instrument".into(),
            state: vec![1, 2, 3],
            parameters: Default::default(),
        });
        let effect = crate::effects::AudioEffect::new(crate::effects::EffectKind::Gain);
        let original_selected = project.find_track_mut(target).unwrap();
        original_selected.gain = 0.7;
        original_selected.pan = -0.25;
        original_selected.effects.push(effect);
        original_selected.muted = true;
        original_selected.solo = true;
        original_selected.armed = true;
        original_selected.monitor = true;
        original_selected.clips.push(Clip::midi(
            "Previously edited part",
            0.0,
            16.0,
            vec![note(72, 2.0, 1.0)],
        ));
        original_selected.render_cache = Some(crate::model::TrackRenderCache {
            path: "chosen-cache.wav".into(),
            signature: "chosen-cache".into(),
            length_beats: 16.0,
            storage: crate::cache::CacheStorage::Persistent,
        });
        project.tracks[0].render_cache = Some(crate::model::TrackRenderCache {
            path: "other-cache.wav".into(),
            signature: "other-cache".into(),
            length_beats: 16.0,
            storage: crate::cache::CacheStorage::Persistent,
        });
        project.master_gain = 0.6;
        let bus = crate::routing::add_bus(&mut project, "Muted composition bus").unwrap();
        crate::routing::set_track_output(
            &mut project,
            target,
            crate::routing::RoutingDestination::Bus(bus),
        )
        .unwrap();
        project.routing.find_bus_mut(bus).unwrap().muted = true;
        project
            .master_effects
            .push(crate::effects::AudioEffect::new(
                crate::effects::EffectKind::Gain,
            ));
        let snapshot = serde_json::to_vec(&project).unwrap();
        let preview = generate(&project, &HarmonySettings::default()).unwrap();
        assert!(
            preview_project(&project, &preview, 0, None)
                .unwrap_err()
                .contains("VST3")
        );
        let isolated = preview_project(&project, &preview, 0, Some(target)).unwrap();
        assert_eq!(isolated.tracks.len(), project.tracks.len());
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
            isolated.tracks.iter().filter(|track| !track.muted).count(),
            1
        );
        assert!(
            isolated
                .tracks
                .iter()
                .all(|track| !track.solo && !track.armed && !track.monitor)
        );
        let selected = isolated.find_track(target).unwrap();
        assert_eq!(selected.kind, TrackKind::Midi);
        assert_eq!(selected.gain, project.find_track(target).unwrap().gain);
        assert_eq!(selected.pan, project.find_track(target).unwrap().pan);
        assert_eq!(
            selected.effects,
            project.find_track(target).unwrap().effects
        );
        assert!(selected.render_cache.is_none());
        assert_eq!(selected.clips[0].name, preview.candidates[0].name);
        assert_eq!(
            serde_json::to_vec(&isolated.tracks[0].clips).unwrap(),
            serde_json::to_vec(&project.tracks[0].clips).unwrap()
        );
        assert_eq!(
            serde_json::to_vec(&isolated.tracks[0].render_cache).unwrap(),
            serde_json::to_vec(&project.tracks[0].render_cache).unwrap()
        );
        assert_eq!(isolated.master_gain, project.master_gain);
        assert_eq!(isolated.master_effects, project.master_effects);
        assert!(isolated.raw_ideas.is_empty());
        assert_eq!(selected.plugin.as_ref().unwrap().state, vec![1, 2, 3]);
        assert_eq!(snapshot, serde_json::to_vec(&project).unwrap());
    }
    #[test]
    fn local_note_phrase_locks_and_rejected_plain_audio_remain_explicit() {
        let mut project = Project::new();
        let source = add_idea(&mut project, "Melody", 0.0, 4.0, vec![note(60, 0.0, 4.0)]);
        let settings = HarmonySettings {
            mode: HarmonyMode::Discover,
            length_beats: 4.0,
            ..Default::default()
        };
        let idea = project.raw_idea_mut(source).unwrap();
        idea.settings.locked_notes = vec![0];
        idea.settings.locked_phrases = vec![PhraseRange {
            start_beat: 0.0,
            end_beat: 4.0,
        }];
        let (layers, _) = collect_layers(&project, &settings, &AtomicBool::new(false)).unwrap();
        assert!(layers[0].warnings[0].contains("Locked"));
        let audio = project.add_track(TrackKind::Audio);
        let mut ordinary = project.find_clip(source).unwrap().clone();
        ordinary.id = Uuid::new_v4();
        let id = ordinary.id;
        project.find_track_mut(audio).unwrap().clips.push(ordinary);
        let error = generate(
            &project,
            &HarmonySettings {
                source_ids: vec![id],
                ..settings
            },
        )
        .unwrap_err();
        assert!(error.contains("Idea layer"));
    }
}
