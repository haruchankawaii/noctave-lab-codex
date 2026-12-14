//! Persistent source-linked ideas and deterministic interpretation, separate from capture DSP.
use crate::model::{Clip, ClipContent, Note, Project};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const DETECTOR_VERSION: u32 = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum InterpretationStrength {
    #[default]
    Exact,
    Balanced,
    Loose,
    Pretty,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PrettyScale {
    #[default]
    Auto,
    Chromatic,
    Major,
    Minor,
}

impl PrettyScale {
    pub const ALL: [Self; 4] = [Self::Auto, Self::Chromatic, Self::Major, Self::Minor];

    pub fn name(self) -> &'static str {
        match self {
            Self::Auto => "Auto · suggested key",
            Self::Chromatic => "Chromatic · keep pitches",
            Self::Major => "Major",
            Self::Minor => "Minor",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PrettyGrid {
    Eighth,
    #[default]
    Sixteenth,
    ThirtySecond,
}

impl PrettyGrid {
    pub const ALL: [Self; 3] = [Self::Eighth, Self::Sixteenth, Self::ThirtySecond];

    pub fn beats(self) -> f64 {
        match self {
            Self::Eighth => 0.5,
            Self::Sixteenth => 0.25,
            Self::ThirtySecond => 0.125,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Eighth => "1/8",
            Self::Sixteenth => "1/16",
            Self::ThirtySecond => "1/32",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PrettySettings {
    pub scale: PrettyScale,
    /// A MIDI pitch class, C = 0. Auto proposes its own key.
    pub key: u8,
    pub grid: PrettyGrid,
    pub simplify: bool,
    /// MIDI velocity only. Original waveform volume is never changed here.
    pub normalize_velocity: bool,
}

impl Default for PrettySettings {
    fn default() -> Self {
        Self {
            scale: PrettyScale::Auto,
            key: 0,
            grid: PrettyGrid::Sixteenth,
            simplify: true,
            normalize_velocity: false,
        }
    }
}

impl PrettySettings {
    pub fn validate(&self) -> Result<(), String> {
        if self.key >= 12 {
            return Err("Pretty key must be a pitch class from C (0) to B (11)".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct IdeaSettings {
    #[serde(default)]
    pub strength: InterpretationStrength,
    #[serde(default)]
    pub pretty: PrettySettings,
    #[serde(default)]
    pub locked: bool,
    #[serde(default)]
    pub lock_pitch: bool,
    #[serde(default)]
    pub lock_rhythm: bool,
    /// Indices belong to the saved interpretation, never a new detector pass.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub locked_notes: Vec<usize>,
    /// Source-relative spans remain stable when fresh phrase segmentation changes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub locked_phrases: Vec<PhraseRange>,
    /// Context only: linking a section never moves or trims source audio.
    #[serde(default)]
    pub section: Option<Uuid>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PitchObservation {
    pub frequency_hz: f32,
    /// Periodicity, not a probability of correct musical intent.
    pub confidence: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PhraseRange {
    pub start_beat: f64,
    pub end_beat: f64,
}

impl IdeaSettings {
    pub fn note_locked(&self, index: usize, note: &Note) -> bool {
        self.locked
            || self.locked_notes.contains(&index)
            || self.locked_phrases.iter().any(|phrase| {
                note.start_beat < phrase.end_beat
                    && note.start_beat + note.length_beats > phrase.start_beat
            })
    }

    fn validate_editorial_locks(&self, notes: &[Note], length: f64) -> Result<(), String> {
        if self.locked_notes.len() > MAX_IDEA_NOTES
            || self.locked_notes.iter().any(|index| *index >= notes.len())
            || self.locked_notes.windows(2).any(|pair| pair[0] >= pair[1])
        {
            return Err("Raw Idea note locks must be unique, ordered saved-note indices".into());
        }
        if self.locked_phrases.len() > MAX_IDEA_NOTES {
            return Err("Raw Idea phrase locks exceed the document limit".into());
        }
        let mut end = 0.0;
        for phrase in &self.locked_phrases {
            if !phrase.start_beat.is_finite()
                || !phrase.end_beat.is_finite()
                || phrase.start_beat < 0.0
                || phrase.start_beat < end - 1e-7
                || phrase.end_beat <= phrase.start_beat
                || phrase.end_beat > length + 1e-7
            {
                return Err("Invalid Raw Idea locked phrase range".into());
            }
            end = phrase.end_beat;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IdeaAnalysis {
    pub signature: String,
    pub detector_version: u32,
    /// Original analysis span. Stale results remain saveable after source edits.
    pub source_length_beats: f64,
    pub role: String,
    pub raw_notes: Vec<Note>,
    pub notes: Vec<Note>,
    pub observations: Vec<PitchObservation>,
    pub phrases: Vec<PhraseRange>,
    pub confidence: f32,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RawIdea {
    pub source: Uuid,
    #[serde(default)]
    pub settings: IdeaSettings,
    #[serde(default)]
    pub analysis: Option<IdeaAnalysis>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rhythm: Option<crate::rhythm::RhythmAnalysis>,
}
impl RawIdea {
    pub fn new(source: Uuid) -> Self {
        Self {
            source,
            settings: IdeaSettings::default(),
            analysis: None,
            rhythm: None,
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        self.settings.pretty.validate()?;
        if let Some(rhythm) = &self.rhythm {
            rhythm.validate()?;
        }
        let Some(analysis) = &self.analysis else {
            if !self.settings.locked_notes.is_empty() || !self.settings.locked_phrases.is_empty() {
                return Err("Analyze the idea before locking individual notes or phrases".into());
            }
            return Ok(());
        };
        if analysis.signature.is_empty() || analysis.signature.len() > 256 {
            return Err("Invalid Raw Idea source signature".into());
        }
        if analysis.detector_version == 0 || analysis.detector_version > DETECTOR_VERSION {
            return Err("Unsupported Raw Idea detector version".into());
        }
        if analysis.role.len() > 128 || analysis.role.trim().is_empty() {
            return Err("Invalid Raw Idea analysis role".into());
        }
        validate_notes(&analysis.raw_notes, analysis.source_length_beats)?;
        validate_notes(&analysis.notes, analysis.source_length_beats)?;
        self.settings
            .validate_editorial_locks(&analysis.notes, analysis.source_length_beats)?;
        if analysis.observations.len() != analysis.raw_notes.len()
            || analysis.phrases.len() > MAX_IDEA_NOTES
            || !valid_confidence(analysis.confidence)
            || analysis.observations.iter().any(|observation| {
                !observation.frequency_hz.is_finite()
                    || !(1.0..=20_000.0).contains(&observation.frequency_hz)
                    || !valid_confidence(observation.confidence)
            })
        {
            return Err("Invalid Raw Idea pitch observations or confidence".into());
        }
        let mut end = 0.0;
        for phrase in &analysis.phrases {
            if !phrase.start_beat.is_finite()
                || !phrase.end_beat.is_finite()
                || phrase.start_beat < 0.0
                || phrase.start_beat < end - 1e-7
                || phrase.end_beat <= phrase.start_beat
                || phrase.end_beat > analysis.source_length_beats + 1e-7
            {
                return Err("Invalid Raw Idea phrase range".into());
            }
            end = phrase.end_beat;
        }
        let mut phrase_index = 0;
        for note in &analysis.raw_notes {
            while analysis
                .phrases
                .get(phrase_index)
                .is_some_and(|phrase| phrase.end_beat < note.start_beat + note.length_beats - 1e-7)
            {
                phrase_index += 1;
            }
            if !analysis.phrases.get(phrase_index).is_some_and(|phrase| {
                note.start_beat >= phrase.start_beat - 1e-7
                    && note.start_beat + note.length_beats <= phrase.end_beat + 1e-7
            }) {
                return Err("Raw Idea phrases must contain every observed note".into());
            }
        }
        if analysis.warnings.len() > 128
            || analysis.warnings.iter().any(|warning| warning.len() > 4096)
        {
            return Err("Raw Idea warnings exceed the document limit".into());
        }
        Ok(())
    }

    /// Correct editable musical data without modifying acoustic observations.
    pub fn correct_note(&mut self, index: usize, mut note: Note) -> Result<bool, String> {
        let analysis = self
            .analysis
            .as_ref()
            .ok_or("Analyze the idea before correcting notes")?;
        let saved = analysis
            .notes
            .get(index)
            .ok_or("Idea note no longer exists")?;
        if self.settings.note_locked(index, saved) {
            return Err("Unlock this note or its phrase before correcting it".into());
        }
        if self.settings.note_locked(index, &note) {
            return Err(
                "A corrected note cannot enter a locked phrase; unlock that phrase first".into(),
            );
        }
        if self.settings.lock_pitch && note.pitch != saved.pitch {
            return Err("Unlock pitch before changing this note's pitch".into());
        }
        if self.settings.lock_rhythm
            && (note.start_beat != saved.start_beat || note.length_beats != saved.length_beats)
        {
            return Err("Unlock rhythm before changing this note's timing".into());
        }
        if note.pitch != saved.pitch {
            note.string_position = None;
        }
        if note == *saved {
            return Ok(false);
        }
        let mut candidate = self.clone();
        candidate.analysis.as_mut().unwrap().notes[index] = note;
        candidate.validate()?;
        *self = candidate;
        Ok(true)
    }

    pub fn set_note_lock(&mut self, index: usize, locked: bool) -> Result<bool, String> {
        if self.settings.locked {
            return Err("Unlock this take before changing individual locks".into());
        }
        let analysis = self
            .analysis
            .as_ref()
            .ok_or("Analyze the idea before locking notes")?;
        if index >= analysis.notes.len() {
            return Err("Idea note no longer exists".into());
        }
        let mut candidate = self.clone();
        match candidate.settings.locked_notes.binary_search(&index) {
            Ok(position) if !locked => {
                candidate.settings.locked_notes.remove(position);
            }
            Err(position) if locked => candidate.settings.locked_notes.insert(position, index),
            _ => return Ok(false),
        }
        candidate.validate()?;
        *self = candidate;
        Ok(true)
    }

    pub fn set_phrase_lock(&mut self, phrase: PhraseRange, locked: bool) -> Result<bool, String> {
        if self.settings.locked {
            return Err("Unlock this take before changing individual locks".into());
        }
        let analysis = self
            .analysis
            .as_ref()
            .ok_or("Analyze the idea before locking phrases")?;
        if locked && !analysis.phrases.contains(&phrase) {
            return Err("Select a detected phrase before locking it".into());
        }
        let mut candidate = self.clone();
        let position = candidate
            .settings
            .locked_phrases
            .iter()
            .position(|saved| *saved == phrase);
        match (position, locked) {
            (Some(position), false) => {
                candidate.settings.locked_phrases.remove(position);
            }
            (None, true) => {
                candidate.settings.locked_phrases.push(phrase);
                candidate
                    .settings
                    .locked_phrases
                    .sort_by(|a, b| a.start_beat.total_cmp(&b.start_beat));
            }
            _ => return Ok(false),
        }
        candidate.validate()?;
        *self = candidate;
        Ok(true)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub enum IdeaPreviewMode {
    Raw,
    Interpreted,
}

pub const MAX_IDEA_NOTES: usize = 65_536;

/// Classifying an explicit musical role avoids treating "Rhythm guitar" as
/// unpitched percussion. Legacy free-text labels retain a melody fallback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdeaRole {
    RhythmGuitar,
    LeadGuitar,
    Bass,
    VocalMelody,
    Synth,
    Drums,
    ChordRoot,
    GenericMelody,
    GenericRhythm,
}

impl IdeaRole {
    pub fn classify(role: &str) -> Self {
        let role = role.trim().to_lowercase();
        if role.contains("guitar") && role.contains("rhythm") {
            Self::RhythmGuitar
        } else if ["drum", "beatbox", "percussion"]
            .iter()
            .any(|word| role.contains(word))
        {
            Self::Drums
        } else if role.contains("bass") {
            Self::Bass
        } else if role.contains("guitar") || role.contains("lead") {
            Self::LeadGuitar
        } else if role.contains("vocal") || role.contains("humm") {
            Self::VocalMelody
        } else if ["synth", "pad", "texture", "ambience"]
            .iter()
            .any(|word| role.contains(word))
        {
            Self::Synth
        } else if role.contains("chord") || role.contains("harmony") || role.contains("root") {
            Self::ChordRoot
        } else if role.contains("rhythm") || role.contains("tapping") {
            Self::GenericRhythm
        } else {
            Self::GenericMelody
        }
    }

    pub fn supports_pitch(self) -> bool {
        !matches!(self, Self::Drums | Self::GenericRhythm)
    }
}

/// The fingerprint follows source playback geometry, source asset and tempo,
/// not editorial names or a track's fader/FX/other clips. Strength and locks
/// reuse the same evidence. Save As callers rebase an otherwise current
/// interpretation's signature when they copy its unchanged source asset.
pub fn source_signature(project: &Project, source: &Clip, role: &str) -> String {
    let asset = match &source.content {
        ClipContent::Audio {
            path,
            source_duration_seconds,
            ..
        } => (path.as_str(), *source_duration_seconds),
        ClipContent::Midi { .. } => ("", 0.0),
    };
    let tempo: Vec<_> = project
        .tempo_map
        .iter()
        .map(|point| (point.beat, point.bpm, point.curve))
        .collect();
    let bytes = serde_json::to_vec(&(
        DETECTOR_VERSION,
        source.id,
        asset,
        source.start_beat,
        source.length_beats,
        source.source_offset_beats,
        project.bpm,
        project.time_signature,
        tempo,
        role.trim().to_lowercase(),
    ))
    .unwrap_or_default();
    // Defined FNV-1a, independent of the Rust standard library's hash choice.
    let hash = bytes
        .iter()
        .fold(14_695_981_039_346_656_037_u64, |hash, byte| {
            (hash ^ u64::from(*byte)).wrapping_mul(1_099_511_628_211)
        });
    format!("idea-v{DETECTOR_VERSION}-{hash:016x}")
}

#[derive(Clone, Debug)]
pub struct InterpretationResult {
    pub notes: Vec<Note>,
    pub warnings: Vec<String>,
}

fn valid_confidence(value: f32) -> bool {
    value.is_finite() && (0.0..=1.0).contains(&value)
}

fn validate_notes(notes: &[Note], length: f64) -> Result<(), String> {
    if !length.is_finite() || length <= 0.0 || notes.len() > MAX_IDEA_NOTES {
        return Err("Invalid Raw Idea source length or note count".into());
    }
    let mut previous_end = 0.0;
    for note in notes {
        if note.pitch > 127
            || !valid_confidence(note.velocity)
            || !note.start_beat.is_finite()
            || note.start_beat < 0.0
            || !note.length_beats.is_finite()
            || note.length_beats <= 0.0
            || note.start_beat + note.length_beats <= note.start_beat
            || note.start_beat < previous_end - 1e-7
            || note.start_beat + note.length_beats > length + 1e-7
        {
            return Err(
                "Raw Idea notes must be finite, ordered, monophonic and inside their source span"
                    .into(),
            );
        }
        if let Some(position) = note.string_position {
            position.validate()?;
        }
        previous_end = note.start_beat + note.length_beats;
    }
    Ok(())
}

fn pretty_in_scale(pitch: u8, key: u8, scale: PrettyScale) -> bool {
    let intervals: &[u8] = match scale {
        PrettyScale::Major => &[0, 2, 4, 5, 7, 9, 11],
        PrettyScale::Minor => &[0, 2, 3, 5, 7, 8, 10],
        PrettyScale::Chromatic => return true,
        PrettyScale::Auto => unreachable!("Auto must resolve to a suggested scale"),
    };
    intervals.contains(&((pitch % 12 + 12 - key) % 12))
}

fn pretty_scale(
    raw: &[Note],
    settings: &PrettySettings,
    warnings: &mut Vec<String>,
) -> Option<(u8, PrettyScale)> {
    if settings.scale == PrettyScale::Chromatic {
        return None;
    }
    if settings.scale != PrettyScale::Auto {
        return Some((settings.key, settings.scale));
    }
    let mut durations = [0.0_f64; 12];
    for note in raw.iter().filter(|note| note.velocity > 0.0) {
        durations[(note.pitch % 12) as usize] += note.length_beats;
    }
    let total: f64 = durations.iter().sum();
    if total <= 0.0 {
        warnings.push("Pretty Auto has no audible pitched evidence to suggest a key; pitch classes are retained.".into());
        return None;
    }
    let mut best = (f64::NEG_INFINITY, 0, PrettyScale::Major);
    for key in 0..12 {
        for scale in [PrettyScale::Major, PrettyScale::Minor] {
            let fit: f64 = durations
                .iter()
                .enumerate()
                .filter(|(pitch, _)| pretty_in_scale(*pitch as u8, key, scale))
                .map(|(_, duration)| *duration)
                .sum();
            let tonic = durations[key as usize];
            let fifth = durations[((key + 7) % 12) as usize];
            let third =
                durations[((key + if scale == PrettyScale::Major { 4 } else { 3 }) % 12) as usize];
            let cadence = raw
                .last()
                .filter(|note| note.velocity > 0.0 && note.pitch % 12 == key)
                .map_or(0.0, |_| 0.03 * total);
            let score = (fit + tonic * 0.06 + fifth * 0.02 + third * 0.015 + cadence) / total;
            if score > best.0 + 1e-12 {
                best = (score, key, scale);
            }
        }
    }
    let key_name = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ][best.1 as usize];
    warnings.push(format!("Pretty Auto proposes {key_name} {} from duration-weighted pitch classes. This is a musical suggestion, not proof of the sung key; choose a manual key or Chromatic to retain intentional chromatic notes.", best.2.name().to_lowercase()));
    Some((best.1, best.2))
}

fn pretty_correct_pitch(
    notes: &mut [Note],
    raw: &[Note],
    key: u8,
    scale: PrettyScale,
    register: (u8, u8),
) {
    if notes.is_empty() {
        return;
    }
    // At most two nearest scale tones are possible. Fixed arrays avoid an
    // allocation per detected note, even for a long recorded reference.
    let choices: Vec<([u8; 2], usize)> = raw
        .iter()
        .map(|note| {
            if pretty_in_scale(note.pitch, key, scale) {
                ([note.pitch; 2], 1)
            } else {
                let mut pitches = [note.pitch; 2];
                let mut count = 0;
                for pitch in [
                    note.pitch.checked_sub(1),
                    note.pitch.checked_add(1).filter(|pitch| *pitch <= 127),
                ]
                .into_iter()
                .flatten()
                {
                    if (register.0..=register.1).contains(&pitch)
                        && pretty_in_scale(pitch, key, scale)
                    {
                        pitches[count] = pitch;
                        count += 1;
                    }
                }
                debug_assert!(count > 0);
                (pitches, count)
            }
        })
        .collect();
    let mut cost = [0.0_f64; 2];
    for (index, value) in cost.iter_mut().enumerate().take(choices[0].1) {
        *value = (i16::from(choices[0].0[index]) - i16::from(raw[0].pitch)).unsigned_abs() as f64
            * raw[0].length_beats;
    }
    let mut parents = vec![[0_usize; 2]; choices.len()];
    for index in 1..choices.len() {
        let expected = i16::from(raw[index].pitch) - i16::from(raw[index - 1].pitch);
        let mut next = [f64::INFINITY; 2];
        for (selected, value) in next.iter_mut().enumerate().take(choices[index].1) {
            let pitch = choices[index].0[selected];
            for (previous, old_cost) in cost.iter().enumerate().take(choices[index - 1].1) {
                let movement = i16::from(pitch) - i16::from(choices[index - 1].0[previous]);
                let reverses_contour = if expected == 0 {
                    movement != 0
                } else {
                    movement != 0 && movement.signum() != expected.signum()
                };
                let candidate = *old_cost
                    + if reverses_contour { 100.0 } else { 0.0 }
                    + f64::from((movement - expected).unsigned_abs()) * 0.08
                    + f64::from((i16::from(pitch) - i16::from(raw[index].pitch)).unsigned_abs())
                        * raw[index].length_beats;
                if candidate < *value {
                    *value = candidate;
                    parents[index][selected] = previous;
                }
            }
        }
        cost = next;
    }
    let mut selected = (0..choices.last().unwrap().1)
        .min_by(|a, b| cost[*a].total_cmp(&cost[*b]))
        .unwrap();
    for index in (0..notes.len()).rev() {
        let pitch = choices[index].0[selected];
        if notes[index].pitch != pitch {
            notes[index].pitch = pitch;
            notes[index].string_position = None;
        }
        selected = parents[index][selected];
    }
}

fn pretty_simplify(notes: Vec<Note>, raw: &[Note], grid: f64) -> Vec<Note> {
    let transition = (grid * 0.75).min(0.18);
    let max_gap = (grid * 0.1).min(0.04);
    let mut groups: Vec<(Note, usize)> = Vec::with_capacity(notes.len());
    for (index, note) in notes.into_iter().enumerate() {
        if let Some((before, last_raw)) = groups.last_mut() {
            let previous = &raw[*last_raw];
            let current = &raw[index];
            let gap = note.start_beat - before.start_beat - before.length_beats;
            // Different raw pitches that converge to one scale tone can be a
            // transition artifact. A same-pitch raw re-attack is never merged.
            if before.pitch == note.pitch
                && previous.pitch != current.pitch
                && (i16::from(previous.pitch) - i16::from(current.pitch)).unsigned_abs() <= 2
                && (previous.pitch != before.pitch || current.pitch != note.pitch)
                && previous.length_beats.min(current.length_beats) <= transition + 1e-7
                && gap <= max_gap + 1e-7
            {
                let weight = before.length_beats + note.length_beats;
                before.velocity = ((f64::from(before.velocity) * before.length_beats
                    + f64::from(note.velocity) * note.length_beats)
                    / weight) as f32;
                before.length_beats = note.start_beat + note.length_beats - before.start_beat;
                before.string_position = None;
                *last_raw = index;
                continue;
            }
        }
        groups.push((note, index));
    }
    groups.into_iter().map(|(note, _)| note).collect()
}

fn pretty_quantize(notes: &mut [Note], grid: f64, length: f64) -> bool {
    if notes.is_empty() {
        return true;
    }
    let slots = ((length + 1e-9) / grid).floor();
    if !slots.is_finite() || slots < notes.len() as f64 {
        return false;
    }
    // Audible breath gaps reserve a grid cell. Sub-grid detector gaps do not
    // introduce extra pauses, and short raw re-attacks still get separate cells.
    let gaps: Vec<f64> = notes
        .windows(2)
        .map(|pair| {
            let gap = pair[1].start_beat - pair[0].start_beat - pair[0].length_beats;
            if gap >= grid * 0.5 - 1e-7 { 1.0 } else { 0.0 }
        })
        .collect();
    let leading = if notes[0].start_beat >= grid * 0.5 - 1e-7 {
        1.0
    } else {
        0.0
    };
    let trailing = if length - notes.last().unwrap().start_beat - notes.last().unwrap().length_beats
        >= grid * 0.5 - 1e-7
    {
        1.0
    } else {
        0.0
    };
    let required = notes.len() as f64 + gaps.iter().sum::<f64>() + leading + trailing;
    if required > slots {
        return false;
    }
    let mut latest = vec![0.0; notes.len()];
    let mut cursor = slots - trailing;
    for index in (0..notes.len()).rev() {
        cursor -= 1.0;
        latest[index] = cursor;
        if index > 0 {
            cursor -= gaps[index - 1];
        }
    }
    let mut previous_end = 0.0;
    for index in 0..notes.len() {
        let minimum = previous_end + if index > 0 { gaps[index - 1] } else { leading };
        let desired_start = (notes[index].start_beat / grid).round();
        let start = desired_start.clamp(minimum, latest[index]);
        let desired_end = ((notes[index].start_beat + notes[index].length_beats) / grid).round();
        let maximum = if index + 1 == notes.len() {
            slots - trailing
        } else {
            let next_start = (notes[index + 1].start_beat / grid).round();
            (latest[index + 1] - gaps[index]).min((next_start - gaps[index]).max(start + 1.0))
        };
        let end = desired_end.clamp(start + 1.0, maximum);
        notes[index].start_beat = start * grid;
        notes[index].length_beats = (end - start) * grid;
        previous_end = end;
    }
    true
}

fn pretty_normalize_velocity(notes: &mut [Note], warnings: &mut Vec<String>) {
    let mut positive: Vec<_> = notes
        .iter()
        .map(|note| note.velocity)
        .filter(|velocity| *velocity > 0.0)
        .collect();
    if positive.is_empty() {
        return;
    }
    positive.sort_by(f32::total_cmp);
    let median = positive[positive.len() / 2];
    let peak = *positive.last().unwrap();
    let gain = (0.62 / median).clamp(0.25, 4.0).min(0.95 / peak);
    for note in notes {
        note.velocity *= gain;
    }
    warnings.push("Pretty MIDI velocity normalization uses one bounded gain from the median, preserving relative accents and silent notes. Original mic audio and recorded volume are unchanged.".into());
}

fn pretty_notes(
    raw: &[Note],
    settings: &PrettySettings,
    length: f64,
    register: (u8, u8),
) -> InterpretationResult {
    let mut warnings = Vec::new();
    let mut notes = raw.to_vec();
    if let Some((key, scale)) = pretty_scale(raw, settings, &mut warnings) {
        pretty_correct_pitch(&mut notes, raw, key, scale, register);
        let corrected = notes
            .iter()
            .zip(raw)
            .filter(|(note, original)| note.pitch != original.pitch)
            .count();
        if corrected > 0 {
            warnings.push(format!("Pretty moved {corrected} note(s) by at most one semitone toward the selected scale. Recorded register is retained; review deliberate passing notes."));
        }
    }
    if settings.simplify {
        notes = pretty_simplify(notes, raw, settings.grid.beats());
        if notes.len() < raw.len() {
            warnings.push(format!("Pretty merged {} short transition note(s) whose corrected pitch matched a neighbor. Same-pitch raw re-attacks and breath gaps are retained; raw detector notes remain available.", raw.len() - notes.len()));
        }
    }
    if !pretty_quantize(&mut notes, settings.grid.beats(), length) {
        warnings.push("Pretty grid cannot fit all notes and breath rests inside this clip. Original timing is retained; choose a finer grid or review the dense phrase before quantizing.".into());
    } else {
        warnings.push(format!("Pretty snaps MIDI boundaries to the {} grid and reserves breath rests of at least half a grid step. This uses project tempo; no tempo was inferred from the recording.", settings.grid.name()));
    }
    if settings.normalize_velocity {
        pretty_normalize_velocity(&mut notes, &mut warnings);
    }
    InterpretationResult { notes, warnings }
}

/// Interpret acoustic evidence without changing it or inventing harmony.
/// Locks refer to an existing interpretation; an ambiguous note-count change
/// preserves the complete previous phrase and returns a review warning.
pub fn interpret_notes(
    raw: &[Note],
    previous: Option<&[Note]>,
    role: &str,
    settings: &IdeaSettings,
    length: f64,
) -> Result<InterpretationResult, String> {
    validate_notes(raw, length)?;
    settings.pretty.validate()?;
    let role = IdeaRole::classify(role);
    let mut warnings = Vec::new();
    let locked = settings.locked
        || settings.lock_pitch
        || settings.lock_rhythm
        || !settings.locked_notes.is_empty()
        || !settings.locked_phrases.is_empty();
    let previous = if locked {
        let previous = previous.ok_or("Analyze the idea before locking its interpretation")?;
        validate_notes(previous, length)?;
        settings.validate_editorial_locks(previous, length)?;
        Some(previous)
    } else {
        None
    };
    if settings.locked {
        return Ok(InterpretationResult {
            notes: previous.unwrap().to_vec(),
            warnings,
        });
    }
    if !role.supports_pitch() {
        return Err(
            "Drum/rhythm interpretation needs the Rhythm Engine; raw audio remains available"
                .into(),
        );
    }
    if let Some(previous) = previous
        && previous.len() != raw.len()
    {
        warnings.push("Locked interpretation retained: the new analysis has a different note count. Review the phrase before unlocking or replacing it.".into());
        return Ok(InterpretationResult {
            notes: previous.to_vec(),
            warnings,
        });
    }
    let mut registered = raw.to_vec();
    if role == IdeaRole::Bass && !settings.lock_pitch {
        map_bass_register(&mut registered, raw, &mut warnings);
    }
    let mut notes = if settings.strength == InterpretationStrength::Pretty {
        let register = if role == IdeaRole::Bass && !settings.lock_pitch {
            (28, 55)
        } else {
            (0, 127)
        };
        let pretty = pretty_notes(&registered, &settings.pretty, length, register);
        if previous.is_some() {
            warnings.extend(pretty.warnings.into_iter().map(|warning| {
                format!("Pretty candidate proposal before locks: {warning} Saved note, phrase, pitch and rhythm locks take precedence; the final interpretation may retain saved fields.")
            }));
        } else {
            warnings.extend(pretty.warnings);
        }
        if let Some(previous) = previous
            && pretty.notes.len() != raw.len()
        {
            warnings.push("Pretty cleanup would change saved note identities while notes, phrases, pitch or rhythm are locked. The previous interpretation is retained; review and unlock before changing the note count.".into());
            return Ok(InterpretationResult {
                notes: previous.to_vec(),
                warnings,
            });
        }
        pretty.notes
    } else {
        registered
    };
    if !settings.lock_rhythm
        && matches!(
            settings.strength,
            InterpretationStrength::Balanced | InterpretationStrength::Loose
        )
    {
        let (grid, amount) = match settings.strength {
            InterpretationStrength::Balanced => (0.25, 0.5),
            InterpretationStrength::Loose => (0.5, 1.0),
            InterpretationStrength::Exact | InterpretationStrength::Pretty => unreachable!(),
        };
        for (index, note) in notes.iter_mut().enumerate() {
            let original = &raw[index];
            // Reserve real rests on both sides before projecting quantized
            // boundaries. Tiny notes and adjacent events cannot disappear.
            let lower = if index == 0 {
                0.0
            } else {
                let before = &raw[index - 1];
                let gap = (original.start_beat - before.start_beat - before.length_beats).max(0.0);
                original.start_beat - gap * 0.5 + gap.min(0.01) * 0.5
            };
            let original_end = original.start_beat + original.length_beats;
            let upper = if index + 1 == raw.len() {
                length
            } else {
                let gap = (raw[index + 1].start_beat - original_end).max(0.0);
                original_end + gap * 0.5 - gap.min(0.01) * 0.5
            };
            let duration = original.length_beats.min(0.01);
            let snap = |beat: f64| {
                let shift = ((beat / grid).round() * grid - beat) * amount;
                beat + if settings.strength == InterpretationStrength::Balanced {
                    shift.clamp(-0.125, 0.125)
                } else {
                    shift
                }
            };
            note.start_beat = snap(original.start_beat).clamp(lower, (upper - duration).max(lower));
            let end = snap(original_end).clamp(
                note.start_beat + duration,
                upper.max(note.start_beat + duration),
            );
            note.length_beats = end - note.start_beat;
        }
    }
    if let Some(previous) = previous {
        for (note, saved) in notes.iter_mut().zip(previous) {
            if settings.lock_pitch {
                note.pitch = saved.pitch;
                note.string_position = saved.string_position;
            }
            if settings.lock_rhythm {
                note.start_beat = saved.start_beat;
                note.length_beats = saved.length_beats;
            }
        }
        for (index, (note, saved)) in notes.iter_mut().zip(previous).enumerate() {
            if settings.note_locked(index, saved) || settings.note_locked(index, note) {
                *note = saved.clone();
            }
        }
        if validate_notes(&notes, length).is_err() {
            warnings.push("Locked note boundaries conflict with the new interpretation. The previous interpretation is retained; review neighboring notes before unlocking or replacing it.".into());
            notes = previous.to_vec();
        }
    }
    if role == IdeaRole::RhythmGuitar {
        warnings.push("Rhythm guitar keeps pitched contour and accents as a monophonic reference; chords, riffs and strums are not generated.".into());
    } else if role == IdeaRole::ChordRoot {
        warnings.push("These pitches are a harmonic reference. Melody or bass notes are not automatically treated as chord roots; harmony candidates require Harmony Fusion.".into());
    } else if role == IdeaRole::Synth {
        warnings.push("Synth/pad interpretation follows one pitched voice; simultaneous chord tones are not transcribed.".into());
    }
    if settings.strength == InterpretationStrength::Loose {
        warnings.push("Loose uses a half-beat timing grid while retaining pitch contour, rests and velocities. It does not invent a harmony or arrangement.".into());
    }
    validate_notes(&notes, length)?;
    Ok(InterpretationResult { notes, warnings })
}

fn map_bass_register(notes: &mut [Note], raw: &[Note], warnings: &mut Vec<String>) {
    if notes.is_empty() {
        return;
    }
    let choices: Vec<Vec<u8>> = raw
        .iter()
        .map(|note| {
            (28..=55)
                .filter(|pitch| pitch % 12 == note.pitch % 12)
                .collect()
        })
        .collect();
    let mut cost: Vec<f64> = choices[0]
        .iter()
        .map(|pitch| (*pitch as f64 - 42.0).abs() * 0.01)
        .collect();
    let mut parents: Vec<Vec<usize>> = vec![vec![0; choices[0].len()]];
    for index in 1..choices.len() {
        let expected = raw[index].pitch as i16 - raw[index - 1].pitch as i16;
        let mut next = Vec::new();
        let mut back = Vec::new();
        for pitch in &choices[index] {
            let mut best = (f64::INFINITY, 0);
            for (previous, before) in choices[index - 1].iter().enumerate() {
                let movement = *pitch as i16 - *before as i16;
                let direction = if movement.signum() != expected.signum() {
                    1000.0
                } else {
                    0.0
                };
                let candidate = cost[previous]
                    + direction
                    + movement.abs() as f64
                    + (movement - expected).abs() as f64 * 0.1;
                if candidate < best.0 {
                    best = (candidate, previous);
                }
            }
            next.push(best.0);
            back.push(best.1);
        }
        cost = next;
        parents.push(back);
    }
    let mut selected = cost
        .iter()
        .enumerate()
        .min_by(|a, b| a.1.total_cmp(b.1))
        .unwrap()
        .0;
    for index in (0..notes.len()).rev() {
        notes[index].pitch = choices[index][selected];
        notes[index].string_position = None;
        selected = parents[index][selected];
    }
    warnings.push("Bass maps detected pitch classes into MIDI 28–55, choosing octaves to preserve contour and reduce jumps. Original pitch observations remain available.".into());
    if notes.windows(2).zip(raw.windows(2)).any(|(notes, raw)| {
        (notes[1].pitch as i16 - notes[0].pitch as i16).signum()
            != (raw[1].pitch as i16 - raw[0].pitch as i16).signum()
    }) {
        warnings.push("The bass register cannot preserve every contour direction in this phrase; review its octave choices.".into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effects::{AudioEffect, EffectKind};
    use crate::model::TrackKind;
    use crate::tempo::{TempoCurve, TempoPoint};

    fn note(pitch: u8, start: f64, length: f64, velocity: f32) -> Note {
        Note {
            pitch,
            start_beat: start,
            length_beats: length,
            velocity,
            string_position: None,
        }
    }

    fn source_project() -> (Project, Clip) {
        let mut project = Project::new();
        let track = project.add_track(TrackKind::Idea);
        let mut source = Clip::midi("Hummed motif", 4.0, 4.0, vec![]);
        source.content = ClipContent::Audio {
            path: "assets/voice.wav".into(),
            peaks: vec![0.1; 8],
            source_duration_seconds: 4.0,
        };
        project
            .find_track_mut(track)
            .unwrap()
            .clips
            .push(source.clone());
        (project, source)
    }

    fn saved_idea() -> RawIdea {
        let (project, source) = source_project();
        let raw_notes = vec![note(69, 0.1, 0.4, 0.6), note(72, 1.0, 0.5, 0.8)];
        RawIdea {
            source: source.id,
            rhythm: None,
            settings: IdeaSettings::default(),
            analysis: Some(IdeaAnalysis {
                signature: source_signature(&project, &source, "Melody"),
                detector_version: DETECTOR_VERSION,
                source_length_beats: source.length_beats,
                role: "Melody".into(),
                notes: raw_notes.clone(),
                raw_notes,
                observations: vec![
                    PitchObservation {
                        frequency_hz: 440.0,
                        confidence: 0.95,
                    },
                    PitchObservation {
                        frequency_hz: 523.25,
                        confidence: 0.91,
                    },
                ],
                phrases: vec![PhraseRange {
                    start_beat: 0.1,
                    end_beat: 1.5,
                }],
                confidence: 0.93,
                warnings: vec![],
            }),
        }
    }

    fn pretty_settings(scale: PrettyScale) -> IdeaSettings {
        IdeaSettings {
            strength: InterpretationStrength::Pretty,
            pretty: PrettySettings {
                scale,
                simplify: false,
                ..Default::default()
            },
            ..Default::default()
        }
    }

    #[test]
    fn pretty_corrects_at_most_one_semitone_and_snaps_boundaries_without_changing_source() {
        let raw = [
            note(61, 0.11, 0.37, 0.3),
            note(64, 0.69, 0.36, 0.8),
            note(67, 1.29, 0.32, 0.5),
        ];
        let original = raw.clone();
        let result = interpret_notes(
            &raw,
            None,
            "Humming",
            &pretty_settings(PrettyScale::Major),
            2.0,
        )
        .unwrap();
        assert_eq!(raw, original);
        assert_ne!(result.notes, raw);
        assert_eq!(result.notes.len(), raw.len());
        for (note, source) in result.notes.iter().zip(&raw) {
            assert!(pretty_in_scale(note.pitch, 0, PrettyScale::Major));
            assert!(note.pitch.abs_diff(source.pitch) <= 1);
            assert_eq!(note.velocity, source.velocity);
            assert!((note.start_beat / 0.25 - (note.start_beat / 0.25).round()).abs() < 1e-9);
            assert!((note.length_beats / 0.25 - (note.length_beats / 0.25).round()).abs() < 1e-9);
        }
        validate_notes(&result.notes, 2.0).unwrap();
    }

    #[test]
    fn pretty_chromatic_keeps_semitone_walk_and_manual_scale_keeps_register_and_contour() {
        let raw: Vec<_> = (60..=72)
            .enumerate()
            .map(|(index, pitch)| note(pitch, index as f64 * 0.25 + 0.02, 0.18, 0.6))
            .collect();
        let chromatic = interpret_notes(
            &raw,
            None,
            "Melody",
            &pretty_settings(PrettyScale::Chromatic),
            3.5,
        )
        .unwrap();
        assert_eq!(
            chromatic
                .notes
                .iter()
                .map(|note| note.pitch)
                .collect::<Vec<_>>(),
            (60..=72).collect::<Vec<_>>()
        );
        let major = interpret_notes(
            &raw,
            None,
            "Melody",
            &pretty_settings(PrettyScale::Major),
            3.5,
        )
        .unwrap();
        assert_eq!(major.notes.len(), raw.len());
        assert!(
            major
                .notes
                .windows(2)
                .all(|pair| pair[1].pitch >= pair[0].pitch)
        );
        assert!(
            major
                .notes
                .iter()
                .zip(&raw)
                .all(|(note, source)| note.pitch.abs_diff(source.pitch) <= 1)
        );
        for pitch in [0, 127] {
            let result = interpret_notes(
                &[note(pitch, 0.0, 0.5, 0.6)],
                None,
                "Melody",
                &pretty_settings(PrettyScale::Major),
                1.0,
            )
            .unwrap();
            assert!(result.notes[0].pitch.abs_diff(pitch) <= 1);
        }
    }

    #[test]
    fn pretty_auto_is_a_deterministic_duration_weighted_key_proposal() {
        let raw = [
            note(60, 0.0, 1.0, 0.6),
            note(64, 1.0, 1.0, 0.6),
            note(67, 2.0, 1.0, 0.6),
            note(60, 3.0, 1.0, 0.6),
        ];
        let settings = pretty_settings(PrettyScale::Auto);
        let first = interpret_notes(&raw, None, "Melody", &settings, 4.25).unwrap();
        let second = interpret_notes(&raw, None, "Melody", &settings, 4.25).unwrap();
        assert_eq!(first.notes, second.notes);
        assert_eq!(first.warnings, second.warnings);
        assert!(
            first
                .warnings
                .iter()
                .any(|warning| warning.contains("proposes C major")
                    && warning.contains("musical suggestion"))
        );
        assert_eq!(
            first
                .notes
                .iter()
                .map(|note| note.pitch)
                .collect::<Vec<_>>(),
            vec![60, 64, 67, 60]
        );
    }

    #[test]
    fn pretty_cleanup_merges_only_corrected_transitions_and_keeps_raw_repeated_attacks() {
        let raw = [
            note(60, 0.0, 0.6, 0.5),
            note(61, 0.6, 0.1, 0.4),
            note(60, 0.7, 0.5, 0.6),
            note(60, 1.2, 0.5, 0.3),
        ];
        let mut settings = pretty_settings(PrettyScale::Major);
        settings.pretty.simplify = true;
        let result = interpret_notes(&raw, None, "Melody", &settings, 2.0).unwrap();
        assert_eq!(result.notes.len(), 2);
        assert_eq!(result.notes[0].pitch, 60);
        assert_eq!(result.notes[1].pitch, 60);
        assert!(
            result.notes[1].start_beat >= result.notes[0].start_beat + result.notes[0].length_beats
        );
        let chromatic = interpret_notes(
            &raw,
            None,
            "Melody",
            &IdeaSettings {
                pretty: PrettySettings {
                    scale: PrettyScale::Chromatic,
                    simplify: true,
                    ..Default::default()
                },
                ..settings
            },
            2.0,
        )
        .unwrap();
        assert_eq!(chromatic.notes.len(), raw.len());
        assert_eq!(
            chromatic
                .notes
                .iter()
                .map(|note| note.pitch)
                .collect::<Vec<_>>(),
            vec![60, 61, 60, 60]
        );
    }

    #[test]
    fn pretty_preserves_breath_rests_and_all_same_pitch_re_attacks() {
        let raw = [
            note(60, 0.13, 0.25, 0.2),
            note(60, 0.4, 0.2, 0.6),
            note(60, 1.4, 0.2, 0.4),
        ];
        let mut settings = pretty_settings(PrettyScale::Major);
        settings.pretty.simplify = true;
        let result = interpret_notes(&raw, None, "Melody", &settings, 2.0).unwrap();
        assert_eq!(result.notes.len(), 3);
        assert!(
            result.notes[2].start_beat - result.notes[1].start_beat - result.notes[1].length_beats
                >= 0.25
        );
        assert!(
            result
                .notes
                .windows(2)
                .all(|pair| pair[1].start_beat >= pair[0].start_beat + pair[0].length_beats)
        );
        assert_eq!(
            result
                .notes
                .iter()
                .map(|note| note.velocity)
                .collect::<Vec<_>>(),
            vec![0.2, 0.6, 0.4]
        );
    }

    #[test]
    fn pretty_refuses_grid_that_would_delete_dense_notes_or_breaths() {
        let raw = [
            note(60, 0.01, 0.02, 0.5),
            note(60, 0.04, 0.02, 0.6),
            note(62, 0.07, 0.02, 0.7),
        ];
        let settings = pretty_settings(PrettyScale::Chromatic);
        let result = interpret_notes(&raw, None, "Melody", &settings, 0.1).unwrap();
        assert_eq!(result.notes, raw);
        assert!(
            result
                .warnings
                .iter()
                .any(|warning| warning.contains("cannot fit"))
        );
        let raw = [note(60, 0.0, 0.25, 0.5), note(62, 0.375, 0.125, 0.6)];
        let result = interpret_notes(&raw, None, "Melody", &settings, 0.5).unwrap();
        assert_eq!(result.notes, raw);
        assert!(
            result
                .warnings
                .iter()
                .any(|warning| warning.contains("breath rests"))
        );
    }

    #[test]
    fn pretty_all_lock_types_keep_saved_fields_and_do_not_rebind_cleanup_indices() {
        let raw = [note(61, 0.11, 0.26, 0.7), note(64, 1.1, 0.2, 0.3)];
        let saved = [note(57, 0.2, 0.4, 0.9), note(60, 1.0, 0.5, 0.6)];
        let mut settings = pretty_settings(PrettyScale::Major);
        settings.locked = true;
        assert_eq!(
            interpret_notes(&raw, Some(&saved), "Melody", &settings, 2.0)
                .unwrap()
                .notes,
            saved
        );
        settings.locked = false;
        settings.lock_pitch = true;
        let pitch = interpret_notes(&raw, Some(&saved), "Melody", &settings, 2.0).unwrap();
        assert_eq!(
            pitch
                .notes
                .iter()
                .map(|note| note.pitch)
                .collect::<Vec<_>>(),
            vec![57, 60]
        );
        settings.lock_pitch = false;
        settings.lock_rhythm = true;
        let rhythm = interpret_notes(&raw, Some(&saved), "Melody", &settings, 2.0).unwrap();
        assert!(
            rhythm
                .notes
                .iter()
                .zip(&saved)
                .all(|(note, saved)| note.start_beat == saved.start_beat
                    && note.length_beats == saved.length_beats)
        );
        settings.lock_rhythm = false;
        for editorial in [
            IdeaSettings {
                locked_notes: vec![0],
                ..settings.clone()
            },
            IdeaSettings {
                locked_phrases: vec![PhraseRange {
                    start_beat: 0.0,
                    end_beat: 0.7,
                }],
                ..settings.clone()
            },
        ] {
            let result = interpret_notes(&raw, Some(&saved), "Melody", &editorial, 2.0).unwrap();
            assert_eq!(result.notes[0], saved[0]);
        }
        let raw = [
            note(60, 0.0, 0.6, 0.5),
            note(61, 0.6, 0.1, 0.4),
            note(60, 0.7, 0.5, 0.6),
        ];
        let saved = raw.clone();
        settings.pretty.simplify = true;
        for editorial in [
            IdeaSettings {
                locked_notes: vec![2],
                ..settings.clone()
            },
            IdeaSettings {
                locked_phrases: vec![PhraseRange {
                    start_beat: 0.6,
                    end_beat: 0.7,
                }],
                ..settings.clone()
            },
            IdeaSettings {
                lock_pitch: true,
                ..settings.clone()
            },
            IdeaSettings {
                lock_rhythm: true,
                ..settings.clone()
            },
        ] {
            let result = interpret_notes(&raw, Some(&saved), "Melody", &editorial, 1.5).unwrap();
            assert_eq!(result.notes, saved);
            assert!(
                result
                    .warnings
                    .iter()
                    .any(|warning| warning.contains("saved note identities"))
            );
        }
    }

    #[test]
    fn pretty_velocity_gain_is_optional_bounded_and_keeps_relative_accents_and_silence() {
        let raw = [
            note(60, 0.0, 0.5, 0.0),
            note(64, 0.5, 0.5, 0.2),
            note(67, 1.0, 0.5, 0.4),
            note(72, 1.5, 0.5, 0.6),
        ];
        let mut settings = pretty_settings(PrettyScale::Chromatic);
        let unchanged = interpret_notes(&raw, None, "Melody", &settings, 2.0).unwrap();
        assert_eq!(
            unchanged
                .notes
                .iter()
                .map(|note| note.velocity)
                .collect::<Vec<_>>(),
            raw.iter().map(|note| note.velocity).collect::<Vec<_>>()
        );
        settings.pretty.normalize_velocity = true;
        let normalized = interpret_notes(&raw, None, "Melody", &settings, 2.0).unwrap();
        assert_eq!(normalized.notes[0].velocity, 0.0);
        assert!((normalized.notes[2].velocity / normalized.notes[1].velocity - 2.0).abs() < 1e-6);
        assert!((normalized.notes[3].velocity / normalized.notes[1].velocity - 3.0).abs() < 1e-6);
        assert!(normalized.notes.iter().all(|note| note.velocity <= 0.95));
        assert!(
            normalized
                .warnings
                .iter()
                .any(|warning| warning.contains("Original mic audio"))
        );
    }

    #[test]
    fn pretty_settings_round_trip_defaults_bounds_and_evidence_are_independent() {
        let legacy: IdeaSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(legacy.pretty, PrettySettings::default());
        let mut idea = saved_idea();
        let evidence = idea.analysis.as_ref().unwrap().clone();
        idea.settings = pretty_settings(PrettyScale::Minor);
        idea.settings.pretty.key = 9;
        idea.settings.pretty.grid = PrettyGrid::ThirtySecond;
        let interpreted =
            interpret_notes(&evidence.raw_notes, None, "Melody", &idea.settings, 4.0).unwrap();
        idea.analysis.as_mut().unwrap().notes = interpreted.notes;
        idea.analysis.as_mut().unwrap().warnings = interpreted.warnings;
        let encoded = serde_json::to_vec(&idea).unwrap();
        let loaded: RawIdea = serde_json::from_slice(&encoded).unwrap();
        assert_eq!(loaded, idea);
        loaded.validate().unwrap();
        let saved = loaded.analysis.as_ref().unwrap();
        assert_eq!(saved.raw_notes, evidence.raw_notes);
        assert_eq!(saved.observations, evidence.observations);
        assert_eq!(saved.phrases, evidence.phrases);
        assert_eq!(saved.signature, evidence.signature);
        idea.settings.pretty.key = 12;
        assert!(idea.validate().is_err());
        let mut missing = RawIdea::new(Uuid::new_v4());
        missing.settings.pretty.key = 255;
        assert!(missing.validate().is_err());
        assert!(interpret_notes(&[], None, "Melody", &missing.settings, 1.0).is_err());
        assert!(serde_json::from_str::<PrettySettings>(r#"{"key": -1}"#).is_err());
        assert!(serde_json::from_str::<PrettySettings>(r#"{"grid": "bad"}"#).is_err());
    }

    #[test]
    fn pretty_explicit_bass_role_maps_register_without_changing_recorded_evidence() {
        let raw = [note(69, 0.11, 0.5, 0.6), note(72, 0.82, 0.45, 0.4)];
        let original = raw.clone();
        let settings = pretty_settings(PrettyScale::Chromatic);
        let bass = interpret_notes(&raw, None, "Bass", &settings, 2.0).unwrap();
        let melody = interpret_notes(&raw, None, "Humming", &settings, 2.0).unwrap();
        assert_eq!(
            bass.notes.iter().map(|note| note.pitch).collect::<Vec<_>>(),
            vec![45, 48]
        );
        assert_eq!(
            melody
                .notes
                .iter()
                .map(|note| note.pitch)
                .collect::<Vec<_>>(),
            vec![69, 72]
        );
        assert_eq!(raw, original);
        for key in 0..12 {
            for scale in [PrettyScale::Major, PrettyScale::Minor] {
                let raw: Vec<_> = (28..=55)
                    .enumerate()
                    .map(|(index, pitch)| note(pitch, index as f64 * 0.5, 0.4, 0.6))
                    .collect();
                let settings = IdeaSettings {
                    pretty: PrettySettings {
                        key,
                        scale,
                        simplify: false,
                        ..Default::default()
                    },
                    strength: InterpretationStrength::Pretty,
                    ..Default::default()
                };
                let result = interpret_notes(&raw, None, "Bass", &settings, 15.0).unwrap();
                assert!(
                    result
                        .notes
                        .iter()
                        .all(|note| (28..=55).contains(&note.pitch))
                );
                assert!(
                    result
                        .notes
                        .iter()
                        .all(|note| pretty_in_scale(note.pitch, key, scale))
                );
            }
        }
        let mut idea = saved_idea();
        let evidence = idea.analysis.as_ref().unwrap().clone();
        idea.settings = settings;
        let interpreted =
            interpret_notes(&evidence.raw_notes, None, "Bass", &idea.settings, 4.0).unwrap();
        idea.analysis.as_mut().unwrap().notes = interpreted.notes;
        assert_eq!(
            idea.analysis.as_ref().unwrap().raw_notes,
            evidence.raw_notes
        );
        assert_eq!(
            idea.analysis.as_ref().unwrap().observations,
            evidence.observations
        );
        assert_eq!(idea.analysis.as_ref().unwrap().phrases, evidence.phrases);
        idea.validate().unwrap();
    }

    #[test]
    fn pretty_keeps_leading_trailing_and_inside_breaths_or_declines_dense_grid() {
        let raw = [
            note(60, 0.4, 0.15, 0.5),
            note(62, 0.6, 0.15, 0.6),
            note(64, 0.8, 0.1, 0.7),
        ];
        let settings = pretty_settings(PrettyScale::Chromatic);
        let declined = interpret_notes(&raw, None, "Melody", &settings, 1.1).unwrap();
        assert_eq!(declined.notes, raw);
        assert!(
            declined
                .warnings
                .iter()
                .any(|warning| warning.contains("cannot fit"))
        );
        let mut settings = settings;
        settings.pretty.grid = PrettyGrid::ThirtySecond;
        let projected = interpret_notes(&raw, None, "Melody", &settings, 1.1).unwrap();
        assert!(projected.notes[0].start_beat >= 0.125);
        assert!(
            projected.notes.last().unwrap().start_beat
                + projected.notes.last().unwrap().length_beats
                <= 0.875 + 1e-7
        );
        validate_notes(&projected.notes, 1.1).unwrap();
    }

    #[test]
    fn pretty_grid_projection_is_finite_monophonic_and_bounded_for_dense_phrases() {
        let mut seed = 3481_u32;
        for grid in PrettyGrid::ALL {
            for count in [0, 1, 2, 6, 24, 80] {
                let mut raw = Vec::new();
                let mut cursor = 0.037;
                for index in 0..count {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    let duration = 0.013 + f64::from(seed % 300) / 1000.0;
                    raw.push(note(48 + (index % 24) as u8, cursor, duration, 0.4));
                    cursor += duration + f64::from(seed % 150) / 1000.0;
                }
                let length = cursor + 0.237;
                let settings = IdeaSettings {
                    strength: InterpretationStrength::Pretty,
                    pretty: PrettySettings {
                        scale: PrettyScale::Chromatic,
                        grid,
                        simplify: true,
                        ..Default::default()
                    },
                    ..Default::default()
                };
                let result = interpret_notes(&raw, None, "Melody", &settings, length).unwrap();
                assert_eq!(result.notes.len(), raw.len());
                validate_notes(&result.notes, length).unwrap();
                assert!(
                    result
                        .notes
                        .iter()
                        .all(|note| note.start_beat.is_finite() && note.length_beats.is_finite())
                );
                if !result
                    .warnings
                    .iter()
                    .any(|warning| warning.contains("cannot fit"))
                {
                    for note in &result.notes {
                        assert!(
                            (note.start_beat / grid.beats()
                                - (note.start_beat / grid.beats()).round())
                            .abs()
                                < 1e-8
                        );
                        assert!(
                            (note.length_beats / grid.beats()
                                - (note.length_beats / grid.beats()).round())
                            .abs()
                                < 1e-8
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn pretty_locked_collisions_and_new_counts_retain_complete_saved_identity() {
        let previous = [note(60, 0.0, 0.8, 0.5), note(62, 0.9, 0.5, 0.6)];
        let raw = [note(65, 0.0, 0.2, 0.5), note(67, 0.3, 0.2, 0.6)];
        let mut settings = pretty_settings(PrettyScale::Chromatic);
        settings.locked_notes = vec![0];
        let retained = interpret_notes(&raw, Some(&previous), "Melody", &settings, 2.0).unwrap();
        assert_eq!(retained.notes, previous);
        assert!(
            retained
                .warnings
                .iter()
                .any(|warning| warning.contains("boundaries conflict"))
        );
        let new_count = [raw[0].clone()];
        let retained =
            interpret_notes(&new_count, Some(&previous), "Melody", &settings, 2.0).unwrap();
        assert_eq!(retained.notes, previous);
        assert!(
            retained
                .warnings
                .iter()
                .any(|warning| warning.contains("different note count"))
        );
    }

    #[test]
    fn pretty_locked_pitch_and_rhythm_warnings_describe_candidate_proposals() {
        let raw = [note(61, 0.11, 0.3, 0.5), note(64, 0.81, 0.3, 0.7)];
        let saved = [note(61, 0.13, 0.29, 0.5), note(64, 0.79, 0.31, 0.7)];
        for (lock_pitch, lock_rhythm) in [(true, false), (false, true)] {
            let settings = IdeaSettings {
                lock_pitch,
                lock_rhythm,
                ..pretty_settings(PrettyScale::Major)
            };
            let result = interpret_notes(&raw, Some(&saved), "Melody", &settings, 1.5).unwrap();
            if lock_pitch {
                assert_eq!(
                    result
                        .notes
                        .iter()
                        .map(|note| note.pitch)
                        .collect::<Vec<_>>(),
                    saved.iter().map(|note| note.pitch).collect::<Vec<_>>()
                );
            }
            if lock_rhythm {
                assert!(
                    result
                        .notes
                        .iter()
                        .zip(&saved)
                        .all(|(note, saved)| note.start_beat == saved.start_beat
                            && note.length_beats == saved.length_beats)
                );
            }
            assert!(result.warnings.iter().any(|warning| {
                warning.contains("candidate proposal before locks")
                    && warning.contains("locks take precedence")
            }));
            assert!(
                result
                    .warnings
                    .iter()
                    .all(|warning| !warning.starts_with("Pretty moved")
                        && !warning.starts_with("Pretty snaps")
                        && !warning.starts_with("Pretty merged"))
            );
        }
    }

    #[test]
    fn exact_balanced_and_loose_have_distinct_deterministic_timing() {
        let raw = [note(69, 0.11, 0.26, 0.73)];
        let exact = interpret_notes(&raw, None, "melody", &IdeaSettings::default(), 2.0).unwrap();
        assert_eq!(exact.notes, raw);
        let mut settings = IdeaSettings {
            strength: InterpretationStrength::Balanced,
            ..Default::default()
        };
        let balanced = interpret_notes(&raw, None, "melody", &settings, 2.0).unwrap();
        assert!((balanced.notes[0].start_beat - 0.055).abs() < 1e-10);
        assert!((balanced.notes[0].length_beats - 0.255).abs() < 1e-10);
        settings.strength = InterpretationStrength::Loose;
        let loose = interpret_notes(&raw, None, "melody", &settings, 2.0).unwrap();
        assert_eq!(loose.notes[0].start_beat, 0.0);
        assert_eq!(loose.notes[0].length_beats, 0.5);
        assert_eq!(loose.notes[0].pitch, raw[0].pitch);
        assert_eq!(loose.notes[0].velocity, raw[0].velocity);
        assert_eq!(
            loose.notes,
            interpret_notes(&raw, None, "melody", &settings, 2.0)
                .unwrap()
                .notes
        );
    }

    #[test]
    fn quantizing_dense_notes_keeps_every_note_rest_and_accent() {
        let raw = [
            note(60, 0.09, 0.02, 0.2),
            note(62, 0.111, 0.02, 0.8),
            note(65, 0.4, 0.03, 0.4),
            note(64, 0.431, 0.02, 0.9),
        ];
        for strength in [
            InterpretationStrength::Balanced,
            InterpretationStrength::Loose,
        ] {
            let result = interpret_notes(
                &raw,
                None,
                "Rhythm guitar",
                &IdeaSettings {
                    strength,
                    ..Default::default()
                },
                1.0,
            )
            .unwrap();
            assert_eq!(result.notes.len(), raw.len());
            for (note, original) in result.notes.iter().zip(&raw) {
                assert_eq!(note.pitch, original.pitch);
                assert_eq!(note.velocity, original.velocity);
                assert!(note.length_beats > 0.0);
                if strength == InterpretationStrength::Balanced {
                    assert!((note.start_beat - original.start_beat).abs() <= 0.125 + 1e-7);
                }
            }
            for pair in result.notes.windows(2) {
                assert!(pair[0].start_beat + pair[0].length_beats < pair[1].start_beat);
            }
            assert!(
                result
                    .warnings
                    .iter()
                    .any(|warning| warning.contains("contour"))
            );
        }
    }

    #[test]
    fn bass_octaves_keep_pitch_class_and_contour_without_changing_raw_evidence() {
        let raw = vec![
            note(69, 0.1, 0.3, 0.6),
            note(72, 0.6, 0.3, 0.8),
            note(67, 1.1, 0.4, 0.4),
            note(67, 1.7, 0.2, 0.2),
        ];
        let original = raw.clone();
        let result = interpret_notes(&raw, None, "Bass", &IdeaSettings::default(), 2.0).unwrap();
        assert_eq!(raw, original);
        assert_eq!(
            result
                .notes
                .iter()
                .map(|note| note.pitch)
                .collect::<Vec<_>>(),
            vec![45, 48, 43, 43]
        );
        for (note, raw) in result.notes.iter().zip(raw) {
            assert_eq!(note.pitch % 12, raw.pitch % 12);
            assert_eq!(note.start_beat, raw.start_beat);
            assert_eq!(note.length_beats, raw.length_beats);
        }
    }

    #[test]
    fn roles_route_pitched_guitar_separately_from_unpitched_rhythm() {
        assert_eq!(IdeaRole::classify("Rhythm guitar"), IdeaRole::RhythmGuitar);
        assert_eq!(IdeaRole::classify("Drums / beatbox"), IdeaRole::Drums);
        assert_eq!(
            IdeaRole::classify("Generic rhythm"),
            IdeaRole::GenericRhythm
        );
        let raw = [note(62, 0.0, 1.0, 0.5)];
        for role in [
            "Rhythm guitar",
            "Lead guitar",
            "Vocal melody",
            "Humming",
            "Texture",
            "Harmony",
            "Melody",
        ] {
            assert!(interpret_notes(&raw, None, role, &IdeaSettings::default(), 2.0).is_ok());
        }
        for role in ["Drums / beatbox", "Percussion", "Generic rhythm", "Tapping"] {
            assert!(interpret_notes(&raw, None, role, &IdeaSettings::default(), 2.0).is_err());
        }
    }

    #[test]
    fn whole_pitch_and_rhythm_locks_preserve_the_requested_previous_fields() {
        let raw = [note(69, 0.11, 0.26, 0.7), note(72, 1.1, 0.2, 0.3)];
        let previous = [note(57, 0.2, 0.4, 0.9), note(60, 1.0, 0.5, 0.6)];
        let whole = interpret_notes(
            &raw,
            Some(&previous),
            "Bass",
            &IdeaSettings {
                locked: true,
                strength: InterpretationStrength::Loose,
                ..Default::default()
            },
            2.0,
        )
        .unwrap();
        assert_eq!(whole.notes, previous);
        let pitch = interpret_notes(
            &raw,
            Some(&previous),
            "Bass",
            &IdeaSettings {
                lock_pitch: true,
                ..Default::default()
            },
            2.0,
        )
        .unwrap();
        let rhythm = interpret_notes(
            &raw,
            Some(&previous),
            "Melody",
            &IdeaSettings {
                lock_rhythm: true,
                strength: InterpretationStrength::Loose,
                ..Default::default()
            },
            2.0,
        )
        .unwrap();
        for index in 0..raw.len() {
            assert_eq!(pitch.notes[index].pitch, previous[index].pitch);
            assert_eq!(pitch.notes[index].start_beat, raw[index].start_beat);
            assert_eq!(rhythm.notes[index].pitch, raw[index].pitch);
            assert_eq!(rhythm.notes[index].start_beat, previous[index].start_beat);
            assert_eq!(
                rhythm.notes[index].length_beats,
                previous[index].length_beats
            );
        }
        assert!(
            interpret_notes(
                &raw,
                None,
                "Melody",
                &IdeaSettings {
                    locked: true,
                    ..Default::default()
                },
                2.0
            )
            .is_err()
        );
    }

    #[test]
    fn changed_note_count_retains_locked_phrase_and_explains_the_conflict() {
        let raw = [note(69, 0.0, 0.2, 0.5), note(72, 0.4, 0.2, 0.8)];
        let previous = [note(60, 0.1, 0.5, 0.6)];
        for settings in [
            IdeaSettings {
                lock_pitch: true,
                ..Default::default()
            },
            IdeaSettings {
                lock_rhythm: true,
                ..Default::default()
            },
        ] {
            let result = interpret_notes(&raw, Some(&previous), "Melody", &settings, 1.0).unwrap();
            assert_eq!(result.notes, previous);
            assert!(
                result
                    .warnings
                    .iter()
                    .any(|warning| warning.contains("different note count"))
            );
        }
    }

    #[test]
    fn interpretation_rejects_nonfinite_overlapping_and_out_of_span_notes() {
        let valid = note(60, 0.1, 0.2, 0.5);
        for invalid in [
            Note {
                start_beat: f64::NAN,
                ..valid.clone()
            },
            Note {
                length_beats: f64::INFINITY,
                ..valid.clone()
            },
            Note {
                pitch: 128,
                ..valid.clone()
            },
            Note {
                velocity: -0.1,
                ..valid.clone()
            },
            Note {
                length_beats: 1.0,
                ..valid.clone()
            },
        ] {
            assert!(
                interpret_notes(&[invalid], None, "Melody", &IdeaSettings::default(), 1.0).is_err()
            );
        }
        assert!(
            interpret_notes(
                &[valid.clone(), valid.clone()],
                None,
                "Melody",
                &IdeaSettings::default(),
                1.0
            )
            .is_err()
        );
        assert!(interpret_notes(&[valid], None, "Melody", &IdeaSettings::default(), 0.0).is_err());
    }

    #[test]
    fn source_signature_ignores_names_mix_locks_effects_and_unrelated_clips() {
        let (mut project, mut source) = source_project();
        let signature = source_signature(&project, &source, "Melody");
        project.name = "Renamed session".into();
        project.master_gain = 0.5;
        project
            .master_effects
            .push(AudioEffect::new(EffectKind::Reverb));
        project.tracks[0].gain = 0.2;
        project.tracks[0]
            .effects
            .push(AudioEffect::new(EffectKind::Eq));
        project.tracks[0]
            .clips
            .push(Clip::midi("Other motif", 20.0, 4.0, vec![]));
        source.name = "Renamed take".into();
        source.locked = true;
        if let ClipContent::Audio { peaks, .. } = &mut source.content {
            *peaks = vec![0.8; 16];
        }
        assert_eq!(signature, source_signature(&project, &source, " melody "));
    }

    #[test]
    fn source_signature_changes_only_when_the_analyzed_source_context_changes() {
        let (project, source) = source_project();
        let signature = source_signature(&project, &source, "Melody");
        let mut changed = source.clone();
        changed.start_beat += 1.0;
        assert_ne!(signature, source_signature(&project, &changed, "Melody"));
        changed = source.clone();
        changed.length_beats += 1.0;
        assert_ne!(signature, source_signature(&project, &changed, "Melody"));
        changed = source.clone();
        changed.source_offset_beats = 0.5;
        assert_ne!(signature, source_signature(&project, &changed, "Melody"));
        changed = source.clone();
        if let ClipContent::Audio { path, .. } = &mut changed.content {
            *path = "different.wav".into();
        }
        assert_ne!(signature, source_signature(&project, &changed, "Melody"));
        assert_ne!(signature, source_signature(&project, &source, "Bass"));
        let mut changed_project = project.clone();
        changed_project
            .tempo_map
            .push(TempoPoint::new(0.0, 90.0, TempoCurve::Linear));
        assert_ne!(
            signature,
            source_signature(&changed_project, &source, "Melody")
        );
    }

    #[test]
    fn persisted_observations_phrases_and_settings_round_trip_independently_of_current_span() {
        let mut idea = saved_idea();
        idea.settings.strength = InterpretationStrength::Balanced;
        idea.settings.lock_pitch = true;
        idea.settings.section = Some(Uuid::new_v4());
        idea.validate().unwrap();
        let json = serde_json::to_vec(&idea).unwrap();
        let loaded: RawIdea = serde_json::from_slice(&json).unwrap();
        assert_eq!(loaded, idea);
        loaded.validate().unwrap();
        assert_eq!(loaded.analysis.unwrap().source_length_beats, 4.0);
    }

    #[test]
    fn detector_v3_snapshot_and_locks_remain_saveable_without_upgrading_its_evidence() {
        let mut legacy = saved_idea();
        let analysis = legacy.analysis.as_mut().unwrap();
        analysis.detector_version = 3;
        analysis.signature = analysis.signature.replacen("idea-v4-", "idea-v3-", 1);
        legacy.settings.lock_pitch = true;
        legacy.settings.locked_notes = vec![0];
        legacy.settings.locked_phrases = analysis.phrases.clone();
        legacy.validate().unwrap();

        let encoded = serde_json::to_vec(&legacy).unwrap();
        let recovered: RawIdea = serde_json::from_slice(&encoded).unwrap();
        recovered.validate().unwrap();
        assert_eq!(recovered, legacy);
        let recovered = recovered.analysis.unwrap();
        assert_eq!(recovered.detector_version, 3);
        assert!(recovered.signature.starts_with("idea-v3-"));

        let (project, source) = source_project();
        let current = source_signature(&project, &source, "Melody");
        assert!(current.starts_with("idea-v4-"));
        assert_ne!(current, recovered.signature);
    }

    #[test]
    fn validation_rejects_misaligned_observations_bad_confidence_and_invalid_phrases() {
        let mut invalid = saved_idea();
        invalid.analysis.as_mut().unwrap().observations.pop();
        assert!(invalid.validate().is_err());
        let mut invalid = saved_idea();
        invalid.analysis.as_mut().unwrap().observations[0].frequency_hz = f32::NAN;
        assert!(invalid.validate().is_err());
        let mut invalid = saved_idea();
        invalid.analysis.as_mut().unwrap().confidence = 1.5;
        assert!(invalid.validate().is_err());
        let mut invalid = saved_idea();
        invalid.analysis.as_mut().unwrap().phrases[0].end_beat = 0.2;
        assert!(invalid.validate().is_err());
        let mut invalid = saved_idea();
        invalid.analysis.as_mut().unwrap().signature.clear();
        assert!(invalid.validate().is_err());
        let mut invalid = saved_idea();
        invalid.analysis.as_mut().unwrap().detector_version += 1;
        assert!(invalid.validate().is_err());
        let mut invalid = saved_idea();
        invalid.analysis.as_mut().unwrap().source_length_beats = f64::INFINITY;
        assert!(invalid.validate().is_err());
    }

    #[test]
    fn note_corrections_are_atomic_and_leave_detector_evidence_unchanged() {
        let mut idea = saved_idea();
        let evidence = idea.analysis.as_ref().unwrap().clone();
        let corrected = note(67, 0.2, 0.35, 0.3);
        assert!(idea.correct_note(0, corrected.clone()).unwrap());
        assert!(!idea.correct_note(0, corrected).unwrap());
        let analysis = idea.analysis.as_ref().unwrap();
        assert_eq!(analysis.raw_notes, evidence.raw_notes);
        assert_eq!(analysis.observations, evidence.observations);
        assert_eq!(analysis.phrases, evidence.phrases);
        assert_eq!(analysis.signature, evidence.signature);
        let before = idea.clone();
        assert!(idea.correct_note(0, note(67, 0.2, 1.0, 0.3)).is_err());
        assert!(idea.correct_note(0, note(67, -0.1, 0.3, 0.3)).is_err());
        assert!(idea.correct_note(1, note(70, 3.8, 0.3, 0.3)).is_err());
        assert!(idea.correct_note(0, note(67, 0.2, 0.35, f32::NAN)).is_err());
        assert_eq!(idea, before);
        idea.settings.lock_pitch = true;
        assert!(idea.correct_note(0, note(66, 0.2, 0.35, 0.3)).is_err());
        assert!(idea.correct_note(0, note(67, 0.25, 0.35, 0.3)).unwrap());
        idea.settings.lock_rhythm = true;
        assert!(idea.correct_note(0, note(67, 0.3, 0.35, 0.3)).is_err());
        assert!(idea.correct_note(0, note(67, 0.25, 0.35, 0.6)).unwrap());
    }

    #[test]
    fn individual_note_and_phrase_locks_preserve_corrections_during_reinterpretation() {
        let raw = [note(69, 0.11, 0.26, 0.7), note(72, 1.1, 0.2, 0.3)];
        let previous = [note(57, 0.2, 0.4, 0.9), note(60, 1.0, 0.5, 0.6)];
        for strength in [
            InterpretationStrength::Exact,
            InterpretationStrength::Balanced,
            InterpretationStrength::Loose,
            InterpretationStrength::Pretty,
        ] {
            for settings in [
                IdeaSettings {
                    strength,
                    locked_notes: vec![0],
                    ..Default::default()
                },
                IdeaSettings {
                    strength,
                    locked_phrases: vec![PhraseRange {
                        start_beat: 0.0,
                        end_beat: 0.7,
                    }],
                    ..Default::default()
                },
            ] {
                let result =
                    interpret_notes(&raw, Some(&previous), "Melody", &settings, 2.0).unwrap();
                assert_eq!(result.notes[0], previous[0]);
                assert_eq!(result.notes[1].pitch, raw[1].pitch);
                assert_eq!(result.notes[1].velocity, raw[1].velocity);
                assert!(interpret_notes(&raw, None, "Melody", &settings, 2.0).is_err());
            }
        }
    }

    #[test]
    fn editorial_locks_never_rebind_when_detector_note_count_changes() {
        let previous = [note(57, 0.2, 0.4, 0.9)];
        let raw = [note(69, 0.11, 0.26, 0.7), note(72, 1.1, 0.2, 0.3)];
        for settings in [
            IdeaSettings {
                locked_notes: vec![0],
                ..Default::default()
            },
            IdeaSettings {
                locked_phrases: vec![PhraseRange {
                    start_beat: 0.0,
                    end_beat: 0.7,
                }],
                ..Default::default()
            },
        ] {
            let result = interpret_notes(&raw, Some(&previous), "Melody", &settings, 2.0).unwrap();
            assert_eq!(result.notes, previous);
            assert!(
                result
                    .warnings
                    .iter()
                    .any(|warning| warning.contains("different note count"))
            );
        }
    }

    #[test]
    fn conflicting_locked_timing_keeps_prior_interpretation_instead_of_overlapping() {
        let previous = [note(60, 0.0, 0.8, 0.5), note(62, 0.9, 0.5, 0.6)];
        let raw = [note(65, 0.0, 0.2, 0.5), note(67, 0.3, 0.2, 0.6)];
        let settings = IdeaSettings {
            locked_notes: vec![0],
            ..Default::default()
        };
        let result = interpret_notes(&raw, Some(&previous), "Melody", &settings, 2.0).unwrap();
        assert_eq!(result.notes, previous);
        assert!(
            result
                .warnings
                .iter()
                .any(|warning| warning.contains("boundaries conflict"))
        );
    }

    #[test]
    fn editorial_locks_validate_saved_identity_and_survive_changed_phrase_segmentation() {
        let mut idea = saved_idea();
        assert!(idea.set_note_lock(0, true).unwrap());
        let phrase = idea.analysis.as_ref().unwrap().phrases[0].clone();
        assert!(idea.set_phrase_lock(phrase.clone(), true).unwrap());
        assert!(idea.correct_note(0, note(67, 0.2, 0.35, 0.3)).is_err());
        idea.analysis.as_mut().unwrap().phrases = vec![
            PhraseRange {
                start_beat: 0.1,
                end_beat: 0.5,
            },
            PhraseRange {
                start_beat: 1.0,
                end_beat: 1.5,
            },
        ];
        idea.validate().unwrap();
        assert!(idea.set_phrase_lock(phrase, false).unwrap());
        assert!(idea.set_note_lock(0, false).unwrap());
        assert!(idea.correct_note(0, note(67, 0.2, 0.35, 0.3)).unwrap());
        for settings in [
            IdeaSettings {
                locked_notes: vec![2],
                ..Default::default()
            },
            IdeaSettings {
                locked_notes: vec![0, 0],
                ..Default::default()
            },
            IdeaSettings {
                locked_notes: vec![1, 0],
                ..Default::default()
            },
            IdeaSettings {
                locked_phrases: vec![PhraseRange {
                    start_beat: f64::NAN,
                    end_beat: 1.0,
                }],
                ..Default::default()
            },
            IdeaSettings {
                locked_phrases: vec![PhraseRange {
                    start_beat: 0.0,
                    end_beat: 5.0,
                }],
                ..Default::default()
            },
        ] {
            let mut invalid = idea.clone();
            invalid.settings = settings;
            assert!(invalid.validate().is_err());
        }
        let mut missing = RawIdea::new(Uuid::new_v4());
        missing.settings.locked_notes.push(0);
        assert!(missing.validate().is_err());
    }

    #[test]
    fn edited_and_locked_ideas_save_recover_and_default_legacy_editorial_fields() {
        let (mut project, source) = source_project();
        let mut idea = saved_idea();
        idea.source = source.id;
        idea.analysis.as_mut().unwrap().signature = source_signature(&project, &source, "Melody");
        idea.correct_note(0, note(67, 0.2, 0.35, 0.3)).unwrap();
        idea.set_note_lock(0, true).unwrap();
        let phrase = idea.analysis.as_ref().unwrap().phrases[0].clone();
        idea.set_phrase_lock(phrase, true).unwrap();
        project.raw_ideas.push(idea.clone());
        // Old evidence remains saveable when a later source trim makes it stale.
        project.find_clip_mut(source.id).unwrap().length_beats = 0.3;
        project.validate().unwrap();
        let path = std::env::temp_dir().join(format!("noctave-idea-edit-{}.json", Uuid::new_v4()));
        let recovery = Project::recovery_path(&path);
        project.save(&path).unwrap();
        project.save_recovery(&path).unwrap();
        assert_eq!(Project::load(&path).unwrap().raw_ideas, project.raw_ideas);
        assert_eq!(
            Project::load_recovery(&path).unwrap().raw_ideas,
            project.raw_ideas
        );
        std::fs::remove_file(path).unwrap();
        std::fs::remove_file(recovery).unwrap();
        let mut legacy = serde_json::to_value(&idea).unwrap();
        let settings = legacy["settings"].as_object_mut().unwrap();
        settings.remove("locked_notes");
        settings.remove("locked_phrases");
        let loaded: RawIdea = serde_json::from_value(legacy).unwrap();
        assert!(
            loaded.settings.locked_notes.is_empty() && loaded.settings.locked_phrases.is_empty()
        );
        loaded.validate().unwrap();
    }

    #[test]
    fn phrase_locks_preserve_rests_and_arbitrarily_short_valid_notes() {
        let phrase = PhraseRange {
            start_beat: 0.6,
            end_beat: 0.8,
        };
        let mut idea = saved_idea();
        idea.analysis.as_mut().unwrap().phrases = vec![
            PhraseRange {
                start_beat: 0.1,
                end_beat: 0.5,
            },
            phrase.clone(),
            PhraseRange {
                start_beat: 1.0,
                end_beat: 1.5,
            },
        ];
        idea.set_phrase_lock(phrase.clone(), true).unwrap();
        assert!(idea.correct_note(0, note(67, 0.65, 0.05, 0.5)).is_err());
        let previous = [note(60, 0.1, 0.05, 0.5)];
        let raw = [note(60, 0.65, 0.05, 0.5)];
        let settings = IdeaSettings {
            locked_phrases: vec![phrase],
            ..Default::default()
        };
        assert_eq!(
            interpret_notes(&raw, Some(&previous), "Melody", &settings, 2.0)
                .unwrap()
                .notes,
            previous
        );
        let previous = [note(60, 0.0, 0.000_000_05, 0.5)];
        let raw = [note(62, 0.0, 0.000_000_05, 0.6)];
        let settings = IdeaSettings {
            locked_phrases: vec![PhraseRange {
                start_beat: 0.0,
                end_beat: 0.000_000_05,
            }],
            ..Default::default()
        };
        assert_eq!(
            interpret_notes(&raw, Some(&previous), "Melody", &settings, 2.0)
                .unwrap()
                .notes,
            previous
        );
    }
}
