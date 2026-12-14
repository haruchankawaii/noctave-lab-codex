//! Versioned, non-destructive project data. Audio assets are immutable sources;
//! clip offsets and lengths describe which portion is played.
use crate::midi_expression::{self, MidiControlPoint};
pub use crate::strings::{StringLayout, StringPosition};
pub use crate::tempo::{TempoCurve, TempoPoint};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;

pub const PROJECT_VERSION: u32 = 1;
pub const EXTERNAL_DRUM_PROJECT_VERSION: u32 = 2;
pub const SHARED_DRUM_PROJECT_VERSION: u32 = 3;
pub const DRUM_AUDIO_PROJECT_VERSION: u32 = 4;
pub const MIXER_ROUTING_PROJECT_VERSION: u32 = 5;
pub const HOST_INSTRUMENT_PROJECT_VERSION: u32 = 6;
const MAX_PROJECT_BYTES: u64 = 256 * 1024 * 1024;
fn version() -> u32 {
    PROJECT_VERSION
}

#[cfg(test)]
mod host_release_tests {
    use super::*;
    use crate::instrument_controls::HostReleaseSettings;

    fn fixture() -> Project {
        let mut project = Project::new();
        let id = project.add_track(TrackKind::Midi);
        project.find_track_mut(id).unwrap().plugin = Some(PluginRef {
            path: "missing-test-instrument.vst3".into(),
            class_id: "0123456789abcdef0123456789abcdef".into(),
            name: "Test instrument".into(), state: vec![1, 2], parameters: Default::default(),
        });
        project
    }

    #[test]
    fn disabled_host_release_keeps_legacy_document_and_cache_fingerprint() {
        use std::hash::{Hash, Hasher};
        let mut project = fixture();
        let track = &project.tracks[0];
        let bytes = serde_json::to_vec(&(&track.clips, &track.plugin, project.bpm, project.time_signature)).unwrap();
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        bytes.hash(&mut hash);
        let legacy = format!("v1-{:016x}", hash.finish());
        assert_eq!(project.render_signature(track), legacy);
        assert!(serde_json::to_value(track).unwrap().get("host_release").is_none());
        project.tracks[0].host_release.hold_ms = 1_500.0;
        assert_eq!(project.render_signature(&project.tracks[0]), legacy);
        assert!(serde_json::to_value(&project.tracks[0]).unwrap().get("host_release").is_some());
        project.tracks[0].host_release.enabled = true;
        let enabled = project.render_signature(&project.tracks[0]);
        assert_ne!(enabled, legacy);
        project.tracks[0].gain = 0.4;
        assert_eq!(project.render_signature(&project.tracks[0]), enabled);
        project.tracks[0].host_release.enabled = false;
        assert_eq!(project.render_signature(&project.tracks[0]), legacy);
    }

    #[test]
    fn enabled_host_release_requires_new_format_and_survives_portable_save() {
        let mut project = fixture();
        project.tracks[0].host_release = HostReleaseSettings { enabled: true, hold_ms: 1_500.0 };
        assert!(project.validate().unwrap_err().contains("format 6"));
        project.version = HOST_INSTRUMENT_PROJECT_VERSION;
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("held.noctave.json");
        project.save_as(&path, directory.path()).unwrap();
        let mut saved = Project::load(&path).unwrap();
        assert_eq!(saved.tracks[0].host_release, project.tracks[0].host_release);
        assert_eq!(saved.tracks[0].plugin, project.tracks[0].plugin);
        saved.tracks[0].host_release.enabled = false;
        saved.save(&path).unwrap();
        assert_eq!(Project::load(&path).unwrap().tracks[0].host_release.hold_ms, 1_500.0);
        saved.tracks[0].host_release.hold_ms = 5_001.0;
        assert!(saved.validate().is_err());
    }
}
fn default_bpm() -> f64 {
    120.0
}
fn default_meter() -> [u8; 2] {
    [4, 4]
}
fn unity() -> f32 {
    1.0
}
fn enabled() -> bool {
    true
}
fn persistent_cache_storage() -> crate::cache::CacheStorage {
    crate::cache::CacheStorage::Persistent
}
fn default_name() -> String {
    "Untitled session".to_owned()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Project {
    #[serde(default = "Uuid::new_v4")]
    pub id: Uuid,
    #[serde(default = "default_name")]
    pub name: String,
    #[serde(default = "version")]
    pub version: u32,
    #[serde(default = "default_bpm")]
    pub bpm: f64,
    /// Absolute musical beats. An empty map retains constant legacy tempo.
    #[serde(default)]
    pub tempo_map: Vec<TempoPoint>,
    #[serde(default = "default_meter")]
    pub time_signature: [u8; 2],
    #[serde(default)]
    pub tracks: Vec<Track>,
    #[serde(default)]
    pub sections: Vec<SongSection>,
    /// User-authored labels or generated chords with explicit typed voicings.
    #[serde(default)]
    pub harmony: Vec<HarmonyEvent>,
    /// Reproducible generator controls. Candidate previews remain transient.
    #[serde(default)]
    pub harmony_generation: crate::harmony::HarmonySettings,
    #[serde(default)]
    pub bass_generation: crate::bass::BassSettings,
    #[serde(default)]
    pub rhythm_settings: crate::rhythm::RhythmSettings,
    #[serde(default)]
    pub drum_calibration: crate::rhythm::DrumCalibration,
    #[serde(default)]
    pub cache_settings: crate::cache::CacheSettings,
    #[serde(default)]
    pub mix_settings: crate::mix_assistant::MixSettings,
    #[serde(default)]
    pub auto_mix_settings: crate::auto_mix::AutoMixSettings,
    #[serde(default)]
    pub master_settings: crate::master_assistant::MasterSettings,
    #[serde(default)]
    pub master_mix_locks: crate::mix_assistant::MixLocks,
    #[serde(default)]
    pub loop_region: Option<[f64; 2]>,
    #[serde(default = "unity")]
    pub master_gain: f32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub master_effects: Vec<crate::effects::AudioEffect>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub master_automation: Vec<crate::automation::AutomationLane>,
    /// Bus/group outputs, sends and detector keys. Empty legacy projects retain
    /// their original direct-to-master playback and document representation.
    #[serde(
        default,
        skip_serializing_if = "crate::routing::MixerRouting::is_empty"
    )]
    pub routing: crate::routing::MixerRouting,
    /// Source-linked intent and analysis; original WAV clips remain immutable.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub raw_ideas: Vec<crate::ideas::RawIdea>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrackKind {
    #[default]
    Audio,
    Midi,
    Idea,
}

/// Capture routing for a single audio track. Slots refer to the input pair
/// chosen for the device; they do not affect existing clips or render caches.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AudioInputSource {
    #[default]
    Mono1,
    Mono2,
    Stereo,
}

impl AudioInputSource {
    pub fn channels(self) -> u16 {
        match self {
            Self::Mono1 | Self::Mono2 => 1,
            Self::Stereo => 2,
        }
    }

    pub fn is_available(self, channels: u32) -> bool {
        match self {
            Self::Mono1 => channels >= 1,
            Self::Mono2 | Self::Stereo => channels >= 2,
        }
    }

    pub fn route_raw_samples(self, samples: [f32; 2]) -> [f32; 2] {
        match self {
            Self::Mono1 => [samples[0]; 2],
            Self::Mono2 => [samples[1]; 2],
            Self::Stereo => samples,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Track {
    #[serde(default = "Uuid::new_v4")]
    pub id: Uuid,
    pub name: String,
    #[serde(default)]
    pub kind: TrackKind,
    #[serde(default)]
    pub muted: bool,
    #[serde(default)]
    pub solo: bool,
    #[serde(default)]
    pub armed: bool,
    #[serde(default)]
    pub monitor: bool,
    /// None marks a legacy track whose source is migrated from device settings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_input: Option<AudioInputSource>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<crate::effects::AudioEffect>,
    #[serde(default = "unity")]
    pub gain: f32,
    #[serde(default)]
    pub pan: f32,
    #[serde(default)]
    pub mix_locks: crate::mix_assistant::MixLocks,
    #[serde(default)]
    pub plugin: Option<PluginRef>,
    /// Optional host note-off extension; source MIDI and vendor state stay intact.
    #[serde(default, skip_serializing_if = "crate::instrument_controls::HostReleaseSettings::is_default")]
    pub host_release: crate::instrument_controls::HostReleaseSettings,
    /// External drum-pad routing retains the source arrangement and instrument.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external_drum_rack: Option<crate::external_drum_rack::ExternalDrumRack>,
    /// Persistent pad ownership guards explicit rebuild/preset transactions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external_drum_pad: Option<crate::external_drum_rack::ExternalDrumPad>,
    /// Recovery-only state from the old per-pad instrument architecture. Shared
    /// MIDI lanes never instantiate this archived VST3 reference.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external_drum_legacy_plugin: Option<PluginRef>,
    /// Live MIDI input filter only; timeline notes retain their own pitches.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub midi_input_note: Option<u8>,
    /// Built-in sound source; mutually exclusive with an external VST3.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native_instrument: Option<crate::synth::NativeInstrument>,
    #[serde(default)]
    pub clips: Vec<Clip>,
    /// User-supplied musical purpose, e.g. "bass", "humming", or "rhythm".
    #[serde(default)]
    pub role: Option<String>,
    /// An empty instrument track reserved for a Raw Idea's MIDI preview. Once
    /// MIDI clips are added it becomes an ordinary arrangement alternative.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idea_preview_owner: Option<Uuid>,
    /// Durable generator provenance, independent of user-editable track names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generated_part: Option<crate::export::GeneratedPartKind>,
    #[serde(default)]
    pub render_cache: Option<TrackRenderCache>,
    #[serde(default = "enabled")]
    pub auto_freeze_allowed: bool,
    /// Optional string editor layout. MIDI pitches remain the audible source of truth.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub string_layout: Option<StringLayout>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub automation: Vec<crate::automation::AutomationLane>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub region_caches: Vec<RegionRenderCache>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TrackRenderCache {
    pub path: String,
    pub signature: String,
    pub length_beats: f64,
    #[serde(default = "persistent_cache_storage")]
    pub storage: crate::cache::CacheStorage,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RegionCacheKind {
    Section,
    Clip,
}

impl RegionCacheKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Section => "Section",
            Self::Clip => "Clip",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RegionRenderCache {
    pub id: Uuid,
    pub kind: RegionCacheKind,
    pub region_id: Uuid,
    pub path: String,
    pub signature: String,
    pub start_beat: f64,
    pub end_beat: f64,
    pub render_end_beat: f64,
    #[serde(default = "persistent_cache_storage")]
    pub storage: crate::cache::CacheStorage,
}

/// A completed replacement recording, with note times relative to its start.
pub struct MidiReplacement {
    pub track: Uuid,
    pub start_beat: f64,
    pub end_beat: f64,
    pub notes: Vec<Note>,
    pub controls: Vec<MidiControlPoint>,
}

/// Derived caches are valid only while their original arrangement, instrument
/// state, tempo and meter match. Mixer controls remain live after rendering.
pub fn render_signature(track: &Track, bpm: f64, meter: [u8; 2]) -> String {
    use std::hash::{Hash, Hasher};
    // Fingering is notation until an instrument exposes an explicit string
    // protocol. Changing an equally pitched tab position must not thaw a valid
    // render or retrigger the voice. Legacy documents keep the exact original
    // serialized fingerprint; copying is only needed when metadata is present.
    let mut playback_clips;
    let clips = if track.clips.iter().any(|clip| match &clip.content {
        ClipContent::Midi { notes } => notes.iter().any(|note| note.string_position.is_some()),
        ClipContent::Audio { .. } => false,
    }) {
        playback_clips = track.clips.clone();
        for clip in &mut playback_clips {
            if let ClipContent::Midi { notes } = &mut clip.content {
                for note in notes {
                    note.string_position = None;
                }
            }
        }
        &playback_clips
    } else {
        &track.clips
    };
    // Preserve legacy fingerprints exactly when no native instrument is set.
    let bytes = if track.plugin.is_some() && !track.host_release.is_bypassed() {
        serde_json::to_vec(&(clips, &track.plugin, track.host_release, bpm, meter))
    } else if let Some(native) = &track.native_instrument {
        serde_json::to_vec(&(
            clips,
            &track.plugin,
            native,
            native.render_version(),
            bpm,
            meter,
        ))
    } else {
        serde_json::to_vec(&(clips, &track.plugin, bpm, meter))
    }
    .unwrap_or_default();
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hash);
    format!("v1-{:016x}", hash.finish())
}

/// Keeps the legacy fingerprint for constant-tempo projects. Point identities
/// are editorial metadata; beat, BPM and outgoing curve affect rendered audio.
pub fn render_signature_with_tempo(
    track: &Track,
    bpm: f64,
    meter: [u8; 2],
    tempo_map: &[TempoPoint],
) -> String {
    use std::hash::{Hash, Hasher};
    let legacy = render_signature(track, bpm, meter);
    if tempo_map.is_empty() {
        return legacy;
    }
    let playback_map: Vec<_> = tempo_map
        .iter()
        .map(|point| (point.beat, point.bpm, point.curve))
        .collect();
    let bytes = serde_json::to_vec(&(legacy, playback_map)).unwrap_or_default();
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hash);
    format!("v2-{:016x}", hash.finish())
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PluginRef {
    pub path: String,
    /// VST3 class identifier as 32 hexadecimal digits.
    pub class_id: String,
    pub name: String,
    #[serde(default)]
    pub state: Vec<u8>,
    /// Normalized edits made after the last captured opaque state. Ordered keys
    /// produce a stable render fingerprint and permit snapshot undo/redo.
    #[serde(default)]
    pub parameters: std::collections::BTreeMap<u32, f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Clip {
    #[serde(default = "Uuid::new_v4")]
    pub id: Uuid,
    pub name: String,
    pub start_beat: f64,
    pub length_beats: f64,
    #[serde(default)]
    /// For audio, this source position is measured at the base project BPM;
    /// tempo automation changes elapsed song time, not immutable source samples.
    pub source_offset_beats: f64,
    #[serde(default)]
    pub locked: bool,
    /// Optional provenance, retained even if the source track is later removed.
    #[serde(default)]
    pub source_clip: Option<Uuid>,
    #[serde(default, skip_serializing_if = "crate::clip_audio::AudioClipEdit::is_default")]
    pub audio_edit: crate::clip_audio::AudioClipEdit,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warp_source: Option<crate::audio_warp::WarpSource>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub midi_controls: Vec<MidiControlPoint>,
    pub content: ClipContent,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum ClipContent {
    Audio {
        path: String,
        #[serde(default)]
        peaks: Vec<f32>,
        #[serde(default)]
        source_duration_seconds: f64,
    },
    Midi {
        notes: Vec<Note>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Note {
    pub pitch: u8,
    pub start_beat: f64,
    pub length_beats: f64,
    pub velocity: f32,
    /// A retained fingering choice, indexed from the lowest physical string.
    /// Ordinary MIDI import and legacy sessions leave this unassigned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub string_position: Option<StringPosition>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SongSection {
    #[serde(default = "Uuid::new_v4")]
    pub id: Uuid,
    pub name: String,
    pub start_beat: f64,
    pub length_beats: f64,
    #[serde(default)]
    pub locked: bool,
    #[serde(default)]
    pub design: crate::song::SectionDesign,
}
impl SongSection {
    pub fn new(name: impl Into<String>, start_beat: f64, length_beats: f64) -> Self {
        Self {
            id: Uuid::new_v4(),
            name: name.into(),
            start_beat,
            length_beats,
            locked: false,
            design: Default::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HarmonyEvent {
    #[serde(default = "Uuid::new_v4")]
    pub id: Uuid,
    pub name: String,
    pub start_beat: f64,
    pub length_beats: f64,
    #[serde(default)]
    pub locked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chord: Option<crate::harmony::ChordData>,
}

#[derive(Clone, Debug)]
pub struct WaveData {
    pub samples: Vec<[f32; 2]>,
    pub sample_rate: u32,
}

impl WaveData {
    pub fn duration_seconds(&self) -> f64 {
        self.samples.len() as f64 / self.sample_rate as f64
    }

    /// Display cache only. The full source is used for playback and rendering.
    pub fn peaks(&self, bins: usize) -> Vec<f32> {
        if bins == 0 || self.samples.is_empty() {
            return Vec::new();
        }
        let chunk = self.samples.len().div_ceil(bins);
        self.samples
            .chunks(chunk)
            .map(|frames| {
                frames
                    .iter()
                    .flat_map(|f| f.iter())
                    .fold(0.0_f32, |peak, v| peak.max(v.abs()))
            })
            .collect()
    }
}

impl Default for Project {
    fn default() -> Self {
        Self::new()
    }
}
impl Project {
    pub fn new() -> Self {
        Self {
            id: Uuid::new_v4(),
            name: default_name(),
            version: PROJECT_VERSION,
            bpm: default_bpm(),
            tempo_map: Vec::new(),
            time_signature: default_meter(),
            tracks: Vec::new(),
            sections: Vec::new(),
            harmony: Vec::new(),
            harmony_generation: Default::default(),
            bass_generation: Default::default(),
            rhythm_settings: Default::default(),
            drum_calibration: Default::default(),
            cache_settings: Default::default(),
            mix_settings: Default::default(),
            auto_mix_settings: Default::default(),
            master_settings: Default::default(),
            master_mix_locks: Default::default(),
            loop_region: None,
            master_gain: 1.0,
            master_effects: Vec::new(),
            master_automation: Vec::new(),
            routing: Default::default(),
            raw_ideas: Vec::new(),
        }
    }

    pub fn add_track(&mut self, kind: TrackKind) -> Uuid {
        let mut track = Track::new(kind);
        let number = self.tracks.iter().filter(|t| t.kind == kind).count() + 1;
        track.name = format!(
            "{} {}",
            match kind {
                TrackKind::Audio => "Audio",
                TrackKind::Midi => "MIDI",
                TrackKind::Idea => "Idea",
            },
            number
        );
        let id = track.id;
        self.tracks.push(track);
        id
    }

    pub fn raw_idea(&self, source: Uuid) -> Option<&crate::ideas::RawIdea> {
        self.raw_ideas.iter().find(|idea| idea.source == source)
    }

    pub fn raw_idea_mut(&mut self, source: Uuid) -> Option<&mut crate::ideas::RawIdea> {
        self.raw_ideas.iter_mut().find(|idea| idea.source == source)
    }

    pub fn ensure_raw_idea(&mut self, source: Uuid) -> &mut crate::ideas::RawIdea {
        if !self.raw_ideas.iter().any(|idea| idea.source == source) {
            self.raw_ideas.push(crate::ideas::RawIdea::new(source));
        }
        self.raw_idea_mut(source).unwrap()
    }

    /// Structural edits clear dangling intent references without modifying a take.
    pub fn prune_raw_ideas(&mut self) {
        let track_ids = self.tracks.iter().map(|track| track.id).collect();
        self.routing.prune_missing_tracks(&track_ids);
        let idea_tracks: std::collections::HashSet<_> = self
            .tracks
            .iter()
            .filter(|track| track.kind == TrackKind::Idea)
            .map(|track| track.id)
            .collect();
        for track in &mut self.tracks {
            if track.idea_preview_owner.is_some_and(|owner| {
                !idea_tracks.contains(&owner)
                    || track.kind != TrackKind::Midi
                    || !track.clips.is_empty()
            }) {
                track.idea_preview_owner = None;
            }
        }
        let sources: std::collections::HashSet<_> = self
            .tracks
            .iter()
            .filter(|track| track.kind == TrackKind::Idea)
            .flat_map(|track| track.clips.iter())
            .filter(|clip| matches!(clip.content, ClipContent::Audio { .. }))
            .map(|clip| clip.id)
            .collect();
        let sections: std::collections::HashSet<_> =
            self.sections.iter().map(|section| section.id).collect();
        self.raw_ideas.retain(|idea| sources.contains(&idea.source));
        if self
            .bass_generation
            .reference_source
            .is_some_and(|id| !sources.contains(&id))
        {
            self.bass_generation.reference_source = None;
        }
        if self
            .rhythm_settings
            .source
            .is_some_and(|id| !sources.contains(&id))
        {
            self.rhythm_settings.source = None;
        }
        if self.rhythm_settings.target.is_some_and(|id| {
            !self
                .tracks
                .iter()
                .any(|t| t.id == id && t.kind == TrackKind::Midi)
        }) {
            self.rhythm_settings.target = None;
        }
        for idea in &mut self.raw_ideas {
            if idea
                .settings
                .section
                .is_some_and(|section| !sections.contains(&section))
            {
                idea.settings.section = None;
            }
        }
        let harmony_sources: std::collections::HashSet<_> = self
            .tracks
            .iter()
            .flat_map(|track| {
                track
                    .clips
                    .iter()
                    .filter(move |clip| {
                        matches!(
                            (track.kind, &clip.content),
                            (TrackKind::Idea, ClipContent::Audio { .. })
                                | (TrackKind::Midi, ClipContent::Midi { .. })
                        )
                    })
                    .map(|clip| clip.id)
            })
            .collect();
        self.harmony_generation
            .source_ids
            .retain(|source| harmony_sources.contains(source));
        if self
            .harmony_generation
            .section
            .is_some_and(|section| !sections.contains(&section))
        {
            self.harmony_generation.section = None;
        }
        if self
            .bass_generation
            .section
            .is_some_and(|id| !sections.contains(&id))
        {
            self.bass_generation.section = None;
        }
        if self
            .bass_generation
            .target
            .is_some_and(|id| !self.tracks.iter().any(|track| track.id == id))
        {
            self.bass_generation.target = None;
        }
        for section in &mut self.sections {
            if section
                .design
                .parent
                .is_some_and(|id| !sections.contains(&id))
            {
                section.design.parent = None;
            }
        }
        let buses: std::collections::HashSet<_> =
            self.routing.buses.iter().map(|bus| bus.id).collect();
        for track in &mut self.tracks {
            let effects: std::collections::HashSet<_> =
                track.effects.iter().map(|effect| effect.id).collect();
            crate::automation::prune_lanes(&mut track.automation, &buses, &effects, &sections);
        }
        for bus in &mut self.routing.buses {
            let effects: std::collections::HashSet<_> =
                bus.effects.iter().map(|effect| effect.id).collect();
            crate::automation::prune_lanes(&mut bus.automation, &buses, &effects, &sections);
        }
        let master_effects: std::collections::HashSet<_> =
            self.master_effects.iter().map(|effect| effect.id).collect();
        crate::automation::prune_lanes(
            &mut self.master_automation,
            &buses,
            &master_effects,
            &sections,
        );
    }

    /// A portable copy changes paths while keeping audio identity and timing.
    /// Only a previously current interpretation is rebased; stale results stay stale.
    pub fn rebase_raw_idea_signatures(&mut self, original: &Self) {
        let updates: Vec<_> = original
            .raw_ideas
            .iter()
            .filter_map(|idea| {
                let analysis = idea.analysis.as_ref()?;
                let old_track = original
                    .tracks
                    .iter()
                    .find(|track| track.clips.iter().any(|clip| clip.id == idea.source))?;
                let old_source = old_track.clips.iter().find(|clip| clip.id == idea.source)?;
                let old_role = old_track.role.as_deref().unwrap_or("melody");
                if analysis.signature
                    != crate::ideas::source_signature(original, old_source, old_role)
                {
                    return None;
                }
                let track = self
                    .tracks
                    .iter()
                    .find(|track| track.clips.iter().any(|clip| clip.id == idea.source))?;
                let source = track.clips.iter().find(|clip| clip.id == idea.source)?;
                Some((
                    idea.source,
                    crate::ideas::source_signature(
                        self,
                        source,
                        track.role.as_deref().unwrap_or("melody"),
                    ),
                ))
            })
            .collect();
        for (source, signature) in updates {
            if let Some(analysis) = self
                .raw_idea_mut(source)
                .and_then(|idea| idea.analysis.as_mut())
            {
                analysis.signature = signature;
            }
        }
        let rhythm_updates: Vec<_> = original
            .raw_ideas
            .iter()
            .filter_map(|idea| {
                let analysis = idea.rhythm.as_ref()?;
                let old_source = original.find_clip(idea.source)?;
                if analysis.signature != crate::rhythm::source_signature(original, old_source) {
                    return None;
                }
                let source = self.find_clip(idea.source)?;
                Some((idea.source, crate::rhythm::source_signature(self, source)))
            })
            .collect();
        for (source, signature) in rhythm_updates {
            if let Some(analysis) = self
                .raw_idea_mut(source)
                .and_then(|idea| idea.rhythm.as_mut())
            {
                analysis.signature = signature;
            }
        }
    }

    pub fn find_track(&self, id: Uuid) -> Option<&Track> {
        self.tracks.iter().find(|t| t.id == id)
    }
    pub fn find_track_mut(&mut self, id: Uuid) -> Option<&mut Track> {
        self.tracks.iter_mut().find(|t| t.id == id)
    }
    pub fn find_clip(&self, id: Uuid) -> Option<&Clip> {
        self.tracks
            .iter()
            .flat_map(|t| &t.clips)
            .find(|c| c.id == id)
    }
    pub fn find_clip_mut(&mut self, id: Uuid) -> Option<&mut Clip> {
        self.tracks
            .iter_mut()
            .flat_map(|t| &mut t.clips)
            .find(|c| c.id == id)
    }
    pub fn duration_beats(&self) -> f64 {
        std::iter::once(self.playback_clip_end_beats())
            .chain(self.sections.iter().map(|s| s.start_beat + s.length_beats))
            .chain(self.harmony.iter().map(|s| s.start_beat + s.length_beats))
            .chain(self.tempo_map.iter().map(|point| point.beat))
            .fold(0.0, f64::max)
    }

    /// Arrangement extent without retained drum source archives or inactive
    /// owned copies. Muted ordinary clips still provide song alignment context,
    /// matching the pre-rack contract. Metadata lanes are added by duration_beats.
    pub fn playback_clip_end_beats(&self) -> f64 {
        self.tracks
            .iter()
            .filter(|track| {
                if crate::external_drum_rack::is_mt_track(track)
                    && track
                        .external_drum_rack
                        .as_ref()
                        .is_some_and(|rack| rack.enabled)
                {
                    return false;
                }
                let Some(marker) = track.external_drum_pad else {
                    return true;
                };
                let Some(source) = self.find_track(marker.source_track) else {
                    return true;
                };
                let Some(rack) = &source.external_drum_rack else {
                    return true;
                };
                if rack.enabled && crate::external_drum_rack::is_mt_track(source) {
                    return true;
                }
                // A stale binding or replaced track remains independent; only
                // verified owned copies are inactive when a rack is disabled.
                !rack.bindings.iter().any(|binding| {
                    binding.track_id == track.id
                        && crate::external_drum_rack::owned_pad(self, source.id, binding).is_some()
                })
            })
            .flat_map(|t| &t.clips)
            .map(Clip::end_beat)
            .fold(0.0, f64::max)
    }
    pub fn meter_beat_length(&self) -> f64 {
        4.0 / f64::from(self.time_signature[1].max(1))
    }

    pub fn beats_per_bar(&self) -> f64 {
        self.time_signature[0] as f64 * 4.0 / self.time_signature[1] as f64
    }

    pub fn tempo_timeline(&self) -> crate::tempo::TempoTimeline {
        // Invalid loaded documents are rejected by validate. Guard in-progress
        // UI/model state as well, so it cannot propagate NaNs into audio.
        crate::tempo::TempoTimeline::new(self.bpm, &self.tempo_map).unwrap_or_else(|_| {
            crate::tempo::TempoTimeline::new(default_bpm(), &[]).expect("Default tempo is valid")
        })
    }
    pub fn tempo_at(&self, beat: f64) -> f64 {
        self.tempo_timeline().tempo_at(beat)
    }
    pub fn seconds_at_beat(&self, beat: f64) -> f64 {
        self.tempo_timeline().seconds_at_beat(beat)
    }
    pub fn beat_at_seconds(&self, seconds: f64) -> f64 {
        self.tempo_timeline().beat_at_seconds(seconds)
    }
    pub fn seconds_between(&self, start: f64, end: f64) -> f64 {
        self.tempo_timeline().seconds_between(start, end)
    }
    /// Returns the absolute ending beat after elapsed seconds from start.
    pub fn advance_beats(&self, start: f64, seconds: f64) -> f64 {
        self.tempo_timeline().advance_beats(start, seconds)
    }
    pub fn next_tempo_boundary(&self, beat: f64) -> Option<f64> {
        self.tempo_timeline().next_tempo_boundary(beat)
    }
    pub fn render_signature(&self, track: &Track) -> String {
        let signature = self.instrument_cache_signature(track);
        if self.routing.has_instrument_outputs(track.id) {
            use std::hash::{Hash, Hasher};
            let mut hash = std::collections::hash_map::DefaultHasher::new();
            (signature, self.routing.instrument_outputs(track.id)).hash(&mut hash);
            return format!("instrument-outputs-v1-{:016x}", hash.finish());
        }
        // Older caches of automated channels may already contain mixer gain.
        if track.automation.is_empty() && self.master_automation.is_empty() {
            signature
        } else {
            format!("pre-mixer-{signature}")
        }
    }

    fn instrument_cache_signature(&self, track: &Track) -> String {
        if let Some(rack) = &track.external_drum_rack
            && rack.shared_instance
            && rack.enabled
            && crate::external_drum_rack::is_mt_track(track)
        {
            use std::hash::{Hash, Hasher};
            let mut source = track.clone();
            // The source arrangement is an archive after conversion. Its
            // shared sample engine instead renders owned child MIDI lanes.
            source.clips.clear();
            let source_signature = render_signature_with_tempo(
                &source,
                self.bpm,
                self.time_signature,
                &self.tempo_map,
            );
            let mut pads: Vec<_> = rack
                .bindings
                .iter()
                .filter_map(|binding| {
                    let child = crate::external_drum_rack::owned_pad(self, track.id, binding)?;
                    Some((
                        binding.input_note,
                        binding.output_note,
                        child.muted,
                        child.solo,
                        render_signature_with_tempo(
                            child,
                            self.bpm,
                            self.time_signature,
                            &self.tempo_map,
                        ),
                    ))
                })
                .collect();
            pads.sort_by_key(|pad| pad.0);
            let routed: Vec<_> = crate::external_drum_rack::audio_routes(self, track.id)
                .into_iter()
                .filter_map(|route| {
                    let child = self.find_track(route.lane)?;
                    Some((
                        route.bus,
                        route.mixer_channel,
                        &child.effects,
                        child.gain,
                        child.pan,
                    ))
                })
                .collect();
            let bytes = if routed.is_empty() {
                serde_json::to_vec(&(source_signature, pads))
            } else {
                serde_json::to_vec(&(source_signature, pads, routed))
            }
            .unwrap_or_default();
            let mut hash = std::collections::hash_map::DefaultHasher::new();
            bytes.hash(&mut hash);
            return format!("shared-drums-v1-{:016x}", hash.finish());
        }
        render_signature_with_tempo(track, self.bpm, self.time_signature, &self.tempo_map)
    }

    /// Extracts playable MIDI notes from `track` whose absolute start lies in
    /// `[start_beat, end_beat)` into a synthetic clip with deterministic `id`.
    pub fn section_midi_clip(
        track: &Track,
        region_id: Uuid,
        start_beat: f64,
        end_beat: f64,
    ) -> Option<Clip> {
        let span = (end_beat - start_beat).max(0.25);
        let mut notes = Vec::new();
        for clip in &track.clips {
            for mut note in clip.effective_notes() {
                if note.velocity <= 0.0
                    || !note.velocity.is_finite()
                    || !note.start_beat.is_finite()
                    || !note.length_beats.is_finite()
                    || note.length_beats <= 0.0
                {
                    continue;
                }
                let abs_start = clip.start_beat + note.start_beat;
                if abs_start >= start_beat - 1e-9 && abs_start < end_beat - 1e-9 {
                    note.start_beat = (abs_start - start_beat).max(0.0);
                    note.string_position = None;
                    notes.push(note);
                }
            }
        }
        if notes.is_empty() {
            return None;
        }
        notes.sort_by(|a, b| {
            a.start_beat
                .total_cmp(&b.start_beat)
                .then(a.pitch.cmp(&b.pitch))
        });
        let span = notes.iter().map(|n| n.start_beat + n.length_beats).fold(span, f64::max);
        use sha2::{Digest, Sha256};
        let mut hash = Sha256::new();
        hash.update(b"Noctave section MIDI slice");
        hash.update(track.id.as_bytes());
        hash.update(region_id.as_bytes());
        let mut bytes: [u8; 16] = hash.finalize()[..16].try_into().unwrap();
        bytes[6] = (bytes[6] & 0x0f) | 0x80;
        bytes[8] = (bytes[8] & 0x3f) | 0x80;
        let mut clip = Clip::midi("Section Slice", start_beat, span, notes);
        clip.id = Uuid::from_bytes(bytes);
        clip.midi_controls = midi_expression::window(
            &midi_expression::schedule(&track.clips), start_beat, start_beat + span,
        );
        Some(clip)
    }

    fn slice_track_clips_for_region(
        track: &mut Track,
        kind: RegionCacheKind,
        region_id: Uuid,
        start_beat: f64,
        end_beat: f64,
    ) {
        match kind {
            RegionCacheKind::Clip => {
                let controls = midi_expression::schedule(&track.clips);
                track.clips.retain(|clip| clip.id == region_id);
                if let Some(clip) = track.clips.first_mut()
                    && matches!(clip.content, ClipContent::Midi { .. })
                {
                    clip.midi_controls = midi_expression::window(&controls, clip.start_beat, clip.end_beat());
                    for point in &mut clip.midi_controls {
                        point.beat += clip.source_offset_beats;
                    }
                }
            }
            RegionCacheKind::Section => {
                track.clips = Self::section_midi_clip(track, region_id, start_beat, end_beat)
                    .into_iter()
                    .collect();
            }
        }
    }

    /// Builds an isolated project containing only `track_id` (plus owned shared
    /// drum lanes) and only MIDI events belonging to `(kind, region_id)`.
    pub fn slice_project_for_region(
        &self,
        track_id: Uuid,
        kind: RegionCacheKind,
        region_id: Uuid,
        start_beat: f64,
        end_beat: f64,
    ) -> Option<Project> {
        let track = self.find_track(track_id)?;
        if track.kind != TrackKind::Midi || !track.has_instrument() {
            return None;
        }
        let lanes: std::collections::HashSet<Uuid> = track
            .external_drum_rack
            .as_ref()
            .filter(|rack| rack.enabled && rack.shared_instance)
            .map(|rack| {
                rack.bindings
                    .iter()
                    .filter_map(|binding| {
                        crate::external_drum_rack::owned_pad(self, track_id, binding)
                            .map(|lane| lane.id)
                    })
                    .collect()
            })
            .unwrap_or_default();
        let mut isolated = self.clone();
        isolated.routing = Default::default();
        isolated.master_gain = 1.0;
        isolated.master_effects.clear();
        isolated.master_automation.clear();
        isolated
            .tracks
            .retain(|t| t.id == track_id || lanes.contains(&t.id));
        isolated.prune_raw_ideas();
        for t in &mut isolated.tracks {
            t.render_cache = None;
            t.region_caches.clear();
            t.effects.clear();
            t.automation.clear();
            t.gain = 1.0;
            t.pan = 0.0;
            t.muted = false;
            t.solo = false;
            Self::slice_track_clips_for_region(t, kind, region_id, start_beat, end_beat);
        }
        let has_playable_notes = isolated.tracks.iter().any(|t| {
            t.clips.iter().any(|clip| {
                clip.effective_notes().iter().any(|note| {
                    note.velocity > 0.0
                        && note.velocity.is_finite()
                        && note.start_beat.is_finite()
                        && note.length_beats.is_finite()
                        && note.length_beats > 0.0
                })
            })
        });
        has_playable_notes.then_some(isolated)
    }

    pub fn region_render_signature(
        &self,
        track: &Track,
        kind: RegionCacheKind,
        region_id: Uuid,
        start_beat: f64,
        end_beat: f64,
    ) -> String {
        use std::hash::{Hash, Hasher};
        let base_sig = if let Some(mut sliced) =
            self.slice_project_for_region(track.id, kind, region_id, start_beat, end_beat)
        {
            // Signature tracks the original track object directly if it isn't on `self` yet
            // or if caller mutated an isolated clone; update with `track`'s current instrument/clips.
            if let Some(target) = sliced.find_track_mut(track.id) {
                *target = track.clone();
                Self::slice_track_clips_for_region(target, kind, region_id, start_beat, end_beat);
            }
            let target_ref = sliced.find_track(track.id).unwrap();
            sliced.render_signature(target_ref)
        } else {
            let mut copy = track.clone();
            Self::slice_track_clips_for_region(&mut copy, kind, region_id, start_beat, end_beat);
            render_signature_with_tempo(&copy, self.bpm, self.time_signature, &self.tempo_map)
        };
        let bytes = serde_json::to_vec(&(
            kind,
            region_id,
            start_beat.to_bits(),
            end_beat.to_bits(),
            base_sig,
        ))
        .unwrap_or_default();
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        bytes.hash(&mut hash);
        format!("region-v1-{:016x}", hash.finish())
    }

    /// Valid region caches for `track`, checking both current arrangement presence and hash signature.
    pub fn valid_region_caches<'a>(&'a self, track: &'a Track) -> Vec<&'a RegionRenderCache> {
        track
            .region_caches
            .iter()
            .filter(|rc| {
                let exists = match rc.kind {
                    RegionCacheKind::Clip => track.clips.iter().any(|c| c.id == rc.region_id)
                        || track.external_drum_rack.as_ref().is_some_and(|rack| {
                            rack.bindings.iter().any(|b| {
                                crate::external_drum_rack::owned_pad(self, track.id, b)
                                    .is_some_and(|pad| pad.clips.iter().any(|c| c.id == rc.region_id))
                            })
                        }),
                    RegionCacheKind::Section => self.sections.iter().any(|s| s.id == rc.region_id),
                };
                exists
                    && rc.signature
                        == self.region_render_signature(
                            track,
                            rc.kind,
                            rc.region_id,
                            rc.start_beat,
                            rc.end_beat,
                        )
            })
            .collect()
    }

    pub fn frozen_clip_ids(&self, track: &Track) -> std::collections::HashSet<Uuid> {
        if track.render_cache.as_ref().is_some_and(|c| c.signature == self.render_signature(track)) {
            return track.clips.iter().map(|clip| clip.id).collect();
        }
        let valid = self.valid_region_caches(track);
        let mut ids: std::collections::HashSet<_> = valid.iter()
            .filter(|rc| rc.kind == RegionCacheKind::Clip).map(|rc| rc.region_id).collect();
        let sections: Vec<_> = valid.iter().filter(|rc| rc.kind == RegionCacheKind::Section).collect();
        if !sections.is_empty() {
            for clip in &track.clips {
                let notes = clip.effective_notes();
                if !notes.is_empty() && notes.iter().all(|n| {
                    let beat = clip.start_beat + n.start_beat;
                    sections.iter().any(|rc| beat >= rc.start_beat - 1e-9 && beat < rc.end_beat - 1e-9)
                }) { ids.insert(clip.id); }
            }
        }
        ids
    }

    pub fn clip_is_frozen(&self, track: &Track, clip: &Clip) -> bool {
        self.frozen_clip_ids(track).contains(&clip.id)
    }

    pub fn set_tempo_map(&mut self, mut points: Vec<TempoPoint>) -> Result<(), String> {
        points.sort_by(|a, b| a.beat.total_cmp(&b.beat));
        self.set_timing(self.bpm, points)
    }

    /// Replacing an existing beat keeps its stable identity. Other points move
    /// only through an explicit map edit, so duplicate positions are rejected.
    pub fn upsert_tempo_point(&mut self, mut point: TempoPoint) -> Result<(), String> {
        let mut points = self.tempo_map.clone();
        if let Some(existing) = points
            .iter_mut()
            .find(|existing| existing.beat == point.beat)
        {
            point.id = existing.id;
            *existing = point;
        } else {
            points.push(point);
        }
        self.set_tempo_map(points)
    }

    /// Keeps audio duration and trimmed source position constant in seconds.
    /// MIDI notes and clip starts remain attached to the musical beat grid.
    pub fn set_bpm(&mut self, bpm: f64) -> Result<(), String> {
        self.set_timing(bpm, self.tempo_map.clone())
    }

    pub(crate) fn set_constant_tempo(&mut self, bpm: f64) -> Result<(), String> {
        self.set_timing(bpm, Vec::new())
    }

    fn set_timing(&mut self, bpm: f64, points: Vec<TempoPoint>) -> Result<(), String> {
        let old = crate::tempo::TempoTimeline::new(self.bpm, &self.tempo_map)?;
        let new = crate::tempo::TempoTimeline::new(bpm, &points)?;
        let mut occupied = std::collections::HashSet::from([self.id]);
        occupied.extend(self.tracks.iter().map(|track| track.id));
        occupied.extend(
            self.tracks
                .iter()
                .flat_map(|track| &track.clips)
                .map(|clip| clip.id),
        );
        occupied.extend(self.sections.iter().map(|section| section.id));
        occupied.extend(self.harmony.iter().map(|chord| chord.id));
        if points.iter().any(|point| !occupied.insert(point.id)) {
            return Err("Duplicate tempo point identifier".into());
        }
        let mut changes = Vec::new();
        for clip in self.tracks.iter().flat_map(|track| &track.clips) {
            if matches!(clip.content, ClipContent::Audio { .. }) {
                let seconds = old.seconds_between(clip.start_beat, clip.end_beat());
                let length = new.advance_beats(clip.start_beat, seconds) - clip.start_beat;
                let offset = clip.source_offset_beats * bpm / self.bpm;
                finite_positive(length, "Audio duration")?;
                finite_nonnegative(offset, "Audio source offset")?;
                changes.push((clip.id, length, offset));
            }
        }
        self.bpm = bpm;
        self.tempo_map = points;
        for (id, length, offset) in changes {
            if let Some(clip) = self.find_clip_mut(id) {
                clip.length_beats = length;
                clip.source_offset_beats = offset;
            }
        }
        Ok(())
    }

    pub fn remove_clip(&mut self, id: Uuid) -> Result<Clip, String> {
        for track in &mut self.tracks {
            if let Some(index) = track.clips.iter().position(|c| c.id == id) {
                if track.clips[index].locked {
                    return Err("Unlock the clip before deleting it".into());
                }
                let removed = track.clips.remove(index);
                self.raw_ideas.retain(|idea| idea.source != id);
                return Ok(removed);
            }
        }
        Err("Clip no longer exists".into())
    }

    /// Replace old MIDI clips intersecting a completed take. Other clips retain
    /// their original note sources/offsets; all tracks commit together or none do.
    pub fn replace_midi_takes(
        &mut self,
        takes: Vec<MidiReplacement>,
    ) -> Result<Vec<(Uuid, Uuid)>, String> {
        let mut candidate = self.clone();
        let mut created = Vec::new();
        let mut tracks = std::collections::HashSet::new();
        for take in takes {
            finite_nonnegative(take.start_beat, "Recording start")?;
            finite_positive(take.end_beat - take.start_beat, "Recording length")?;
            if !tracks.insert(take.track) {
                return Err("A recording transaction contains duplicate tracks".into());
            }
            let track = candidate
                .find_track_mut(take.track)
                .ok_or("Recording track no longer exists")?;
            if track.kind != TrackKind::Midi {
                return Err("MIDI recordings need a MIDI track".into());
            }
            if track.clips.iter().any(|clip| {
                clip.locked && clip.start_beat < take.end_beat && clip.end_beat() > take.start_beat
            }) {
                return Err(format!(
                    "Unlock clips in {} before replacement recording",
                    track.name
                ));
            }
            let mut retained = Vec::new();
            for clip in std::mem::take(&mut track.clips) {
                if clip.end_beat() <= take.start_beat || clip.start_beat >= take.end_beat {
                    retained.push(clip);
                    continue;
                }
            }
            let mut clip = Clip::midi(
                "MIDI take",
                take.start_beat,
                take.end_beat - take.start_beat,
                take.notes,
            );
            clip.midi_controls = take.controls;
            created.push((take.track, clip.id));
            retained.push(clip);
            retained.sort_by(|a, b| a.start_beat.total_cmp(&b.start_beat));
            track.clips = retained;
            track.render_cache = None;
            track.idea_preview_owner = None;
        }
        candidate.validate()?;
        *self = candidate;
        Ok(created)
    }

    pub fn move_clip(
        &mut self,
        clip_id: Uuid,
        track_id: Uuid,
        start_beat: f64,
    ) -> Result<(), String> {
        finite_nonnegative(start_beat, "Clip start")?;
        let clip = self.find_clip(clip_id).ok_or("Clip no longer exists")?;
        if clip.locked {
            return Err("Unlock the clip before moving it".into());
        }
        let target = self.find_track(track_id).ok_or("Track no longer exists")?;
        if matches!(clip.content, ClipContent::Midi { .. }) && target.kind != TrackKind::Midi {
            return Err("MIDI clips need a MIDI track".into());
        }
        if matches!(clip.content, ClipContent::Audio { .. }) && target.kind == TrackKind::Midi {
            return Err("Audio clips need an audio or idea track".into());
        }
        let target_is_idea = target.kind == TrackKind::Idea;
        let idea = self.raw_idea(clip_id).cloned();
        let mut clip = self.remove_clip(clip_id)?;
        if matches!(clip.content, ClipContent::Audio { .. }) {
            let seconds = self.seconds_between(clip.start_beat, clip.end_beat());
            clip.length_beats = self.advance_beats(start_beat, seconds) - start_beat;
        }
        clip.start_beat = start_beat;
        let target = self
            .find_track_mut(track_id)
            .ok_or("Track no longer exists")?;
        target.clips.push(clip);
        target.idea_preview_owner = None;
        if target_is_idea && let Some(idea) = idea {
            self.raw_ideas.push(idea);
        }
        Ok(())
    }

    pub fn duplicate_clip(&mut self, clip_id: Uuid) -> Result<Uuid, String> {
        let timing = self.tempo_timeline();
        for track in &mut self.tracks {
            if let Some(clip) = track.clips.iter().find(|c| c.id == clip_id) {
                let mut copy = clip.clone();
                copy.id = Uuid::new_v4();
                copy.start_beat = copy.end_beat();
                if matches!(clip.content, ClipContent::Audio { .. }) {
                    let seconds = timing.seconds_between(clip.start_beat, clip.end_beat());
                    copy.length_beats =
                        timing.advance_beats(copy.start_beat, seconds) - copy.start_beat;
                }
                copy.locked = false;
                let id = copy.id;
                track.clips.push(copy);
                return Ok(id);
            }
        }
        Err("Clip no longer exists".into())
    }

    /// `at_beat` is an absolute song position. Both halves retain the source.
    pub fn split_clip(&mut self, clip_id: Uuid, at_beat: f64) -> Result<Uuid, String> {
        if !at_beat.is_finite() {
            return Err("Split position must be finite".into());
        }
        let timing = self.tempo_timeline();
        let bpm = self.bpm;
        for track in &mut self.tracks {
            if let Some(index) = track.clips.iter().position(|c| c.id == clip_id) {
                let clip = &track.clips[index];
                if clip.locked {
                    return Err("Unlock the clip before splitting it".into());
                }
                let left_length = at_beat - clip.start_beat;
                if left_length <= 0.0 || left_length >= clip.length_beats {
                    return Err("Split position must be inside the clip".into());
                }
                let mut right = clip.clone();
                right.id = Uuid::new_v4();
                right.start_beat = at_beat;
                right.length_beats -= left_length;
                right.source_offset_beats += if matches!(clip.content, ClipContent::Audio { .. }) {
                    timing.seconds_between(clip.start_beat, at_beat) * bpm / 60.0
                } else {
                    left_length
                };
                track.clips[index].length_beats = left_length;
                let id = right.id;
                track.clips.insert(index + 1, right);
                return Ok(id);
            }
        }
        Err("Clip no longer exists".into())
    }

    pub fn audio_crossfade_previous(&self, id: Uuid) -> Option<Uuid> {
        let track = self.tracks.iter().find(|track| track.clips.iter().any(|clip| clip.id == id))?;
        let right = track.clips.iter().find(|clip| clip.id == id)?;
        if right.locked || !matches!(right.content, ClipContent::Audio { .. }) {
            return None;
        }
        let left = track.clips.iter().filter(|clip| {
            clip.start_beat < right.start_beat && clip.end_beat() > right.start_beat
        }).max_by(|a, b| a.start_beat.total_cmp(&b.start_beat))?;
        if left.locked || left.end_beat() > right.end_beat()
            || !matches!(left.content, ClipContent::Audio { .. })
            || track.clips.iter().any(|clip| {
                clip.id != left.id && clip.id != right.id
                    && clip.start_beat < left.end_beat() && clip.end_beat() > right.start_beat
            })
        {
            return None;
        }
        Some(left.id)
    }

    pub fn crossfade_audio_clip(&mut self, id: Uuid) -> Result<(), String> {
        use crate::clip_audio::ClipFade;
        let prior = self.audio_crossfade_previous(id)
            .ok_or("Overlap two unlocked audio clips with the second clip extending past the first")?;
        let left = self.find_clip(prior).unwrap();
        let right = self.find_clip(id).unwrap();
        let overlap = self.seconds_between(right.start_beat, left.end_beat());
        let left_end = self.clip_audio_span(left)[1];
        let right_start = self.clip_audio_span(right)[0];
        let fade_out = ClipFade::new(left_end - overlap, left_end).ok_or("Crossfade overlap is too small")?;
        let fade_in = ClipFade::new(right_start, right_start + overlap).ok_or("Crossfade overlap is too small")?;
        self.find_clip_mut(prior).unwrap().audio_edit.fade_out = Some(fade_out);
        self.find_clip_mut(id).unwrap().audio_edit.fade_in = Some(fade_in);
        Ok(())
    }

    pub fn clip_audio_span(&self, clip: &Clip) -> [f64; 2] {
        let offset = clip.source_offset_beats * 60.0 / self.bpm;
        [offset, offset + self.seconds_between(clip.start_beat, clip.end_beat())]
    }

    /// Adjusts the visible bounds without changing notes or WAV files.
    pub fn trim_clip(
        &mut self,
        clip_id: Uuid,
        start_beat: f64,
        length_beats: f64,
    ) -> Result<(), String> {
        finite_nonnegative(start_beat, "Clip start")?;
        finite_positive(length_beats, "Clip length")?;
        let timing = self.tempo_timeline();
        let bpm = self.bpm;
        let clip = self.find_clip_mut(clip_id).ok_or("Clip no longer exists")?;
        if clip.locked {
            return Err("Unlock the clip before trimming it".into());
        }
        let offset = clip.source_offset_beats
            + if matches!(clip.content, ClipContent::Audio { .. }) {
                timing.seconds_between(clip.start_beat, start_beat) * bpm / 60.0
            } else {
                start_beat - clip.start_beat
            };
        finite_nonnegative(offset, "Source offset")?;
        clip.source_offset_beats = offset;
        clip.start_beat = start_beat;
        clip.length_beats = length_beats;
        Ok(())
    }

    pub fn validate(&self) -> Result<(), String> {
        if !(PROJECT_VERSION..=HOST_INSTRUMENT_PROJECT_VERSION).contains(&self.version) {
            return Err(format!(
                "Unsupported project version {} (this app supports {})",
                self.version, HOST_INSTRUMENT_PROJECT_VERSION
            ));
        }
        if self.version < HOST_INSTRUMENT_PROJECT_VERSION
            && self.tracks.iter().any(|track| !track.host_release.is_bypassed())
        {
            return Err("DAW note hold requires project format 6 (Noctave 0.29 or later)".into());
        }
        if self.version < MIXER_ROUTING_PROJECT_VERSION
            && (!self.routing.is_empty() || crate::routing::has_vst_effects(self))
        {
            return Err(
                "Mixer routing and VST3 effects require project format 5 (Noctave 0.28 or later)"
                    .into(),
            );
        }
        if self.version < EXTERNAL_DRUM_PROJECT_VERSION
            && self.tracks.iter().any(|track| {
                track.external_drum_rack.is_some()
                    || track.external_drum_pad.is_some()
                    || track.midi_input_note.is_some()
            })
        {
            return Err(
                "External drum routing requires project format 2 (Noctave 0.18 or later)".into(),
            );
        }
        if self.version < SHARED_DRUM_PROJECT_VERSION
            && self.tracks.iter().any(|track| {
                track
                    .external_drum_rack
                    .as_ref()
                    .is_some_and(|rack| rack.shared_instance)
                    || track.external_drum_legacy_plugin.is_some()
            })
        {
            return Err(
                "Shared drum lanes require project format 3 (Noctave 0.19 or later)".into(),
            );
        }
        if self.version < DRUM_AUDIO_PROJECT_VERSION
            && self.tracks.iter().any(|track| {
                track.external_drum_rack.as_ref().is_some_and(|rack| {
                    rack.bindings.iter().any(|binding| {
                        binding.audio_output.is_some() || binding.mixer_channel.is_some()
                    })
                })
            })
        {
            return Err(
                "Drum audio routing requires project format 4 (Noctave 0.20 or later)".into(),
            );
        }
        if !self.bpm.is_finite() || !(20.0..=400.0).contains(&self.bpm) {
            return Err("Tempo must be between 20 and 400 BPM".into());
        }
        crate::tempo::TempoTimeline::new(self.bpm, &self.tempo_map)?;
        let [numerator, denominator] = self.time_signature;
        if numerator == 0
            || numerator > 32
            || denominator == 0
            || denominator > 32
            || !denominator.is_power_of_two()
        {
            return Err("Meter needs 1–32 beats and a power-of-two denominator up to 32".into());
        }
        check_gain(self.master_gain, "Master gain")?;
        crate::effects::validate_chain(&self.master_effects)?;
        if let Some([start, end]) = self.loop_region {
            finite_nonnegative(start, "Loop start")?;
            if !end.is_finite() || end <= start {
                return Err("Loop end must follow loop start".into());
            }
        }
        let mut ids = std::collections::HashSet::new();
        ids.insert(self.id);
        for point in &self.tempo_map {
            if !ids.insert(point.id) {
                return Err("Duplicate tempo point identifier".into());
            }
        }
        for track in &self.tracks {
            if !ids.insert(track.id) {
                return Err("Duplicate track or clip identifier".into());
            }
            check_gain(track.gain, "Track gain")?;
            track.host_release.validate()?;
            if let Some(owner) = track.idea_preview_owner
                && (track.kind != TrackKind::Midi
                    || !track.clips.is_empty()
                    || self
                        .find_track(owner)
                        .is_none_or(|idea| idea.kind != TrackKind::Idea))
            {
                return Err(
                    "An Idea preview must be an empty MIDI track linked to an existing Idea layer"
                        .into(),
                );
            }
            crate::external_drum_rack::validate_track(track)?;
            crate::effects::validate_chain(&track.effects)?;
            if let Some(layout) = &track.string_layout {
                if track.kind != TrackKind::Midi {
                    return Err("String rolls must be placed on MIDI tracks".into());
                }
                layout.validate()?;
            }
            if let Some(cache) = &track.render_cache {
                if cache.path.is_empty() || cache.signature.is_empty() {
                    return Err("Rendered track is missing its cache path or signature".into());
                }
                finite_positive(cache.length_beats, "Rendered track length")?;
            }
            for rc in &track.region_caches {
                if !ids.insert(rc.id) {
                    return Err("Duplicate track, clip, or region cache identifier".into());
                }
                if rc.path.is_empty() || rc.signature.is_empty() {
                    return Err("Region render cache is missing its path or signature".into());
                }
                finite_nonnegative(rc.start_beat, "Region cache start")?;
                finite_positive(rc.end_beat - rc.start_beat, "Region cache length")?;
                finite_positive(rc.render_end_beat - rc.start_beat, "Region cache render length")?;
            }
            if !track.pan.is_finite() || !(-1.0..=1.0).contains(&track.pan) {
                return Err("Pan must be between -1 and 1".into());
            }
            for plugin in track
                .plugin
                .iter()
                .chain(track.external_drum_legacy_plugin.iter())
            {
                if plugin.path.is_empty()
                    || plugin.class_id.len() != 32
                    || !plugin.class_id.bytes().all(|b| b.is_ascii_hexdigit())
                {
                    return Err(format!("Invalid VST3 reference on {}", track.name));
                }
                if plugin
                    .parameters
                    .values()
                    .any(|value| !value.is_finite() || !(0.0..=1.0).contains(value))
                {
                    return Err(format!(
                        "Invalid normalized VST3 parameter value on {}",
                        track.name
                    ));
                }
            }
            if let Some(native) = &track.native_instrument {
                if track.kind != TrackKind::Midi || track.plugin.is_some() {
                    return Err(
                        "A native instrument needs a MIDI track without a VST3 instrument".into(),
                    );
                }
                native.validate()?;
            }
            for clip in &track.clips {
                if !ids.insert(clip.id) {
                    return Err("Duplicate track or clip identifier".into());
                }
                finite_nonnegative(clip.start_beat, "Clip start")?;
                finite_positive(clip.length_beats, "Clip length")?;
                finite_nonnegative(clip.source_offset_beats, "Source offset")?;
                match &clip.content {
                    ClipContent::Audio {
                        path,
                        peaks,
                        source_duration_seconds,
                    } => {
                        if !clip.midi_controls.is_empty() {
                            return Err("MIDI controllers require a MIDI clip".into());
                        }
                        clip.audio_edit.validate()?;
                        if let Some(source) = &clip.warp_source {
                            source.validate()?;
                            finite_positive(*source_duration_seconds, "Tempo-fit asset duration")?;
                        }
                        if path.is_empty() {
                            return Err("Audio clip is missing its source path".into());
                        }
                        if track.kind == TrackKind::Midi {
                            return Err("Audio clips cannot be placed on MIDI tracks".into());
                        }
                        if peaks.iter().any(|p| !p.is_finite() || *p < 0.0) {
                            return Err("Invalid audio waveform cache".into());
                        }
                        finite_nonnegative(*source_duration_seconds, "Audio source duration")?;
                    }
                    ClipContent::Midi { notes } => {
                        if !clip.audio_edit.is_default() || clip.warp_source.is_some() {
                            return Err("Clip gain, fades and tempo fit require audio".into());
                        }
                        if track.kind != TrackKind::Midi {
                            return Err("MIDI clips must be placed on MIDI tracks".into());
                        }
                        for point in &clip.midi_controls {
                            finite_nonnegative(point.beat, "MIDI controller position")?;
                            if !point.control.is_valid() {
                                return Err("MIDI controller value exceeds its range".into());
                            }
                        }
                        for note in notes {
                            if note.pitch > 127 {
                                return Err("MIDI note pitch exceeds 127".into());
                            }
                            if let Some(position) = note.string_position {
                                position.validate()?;
                                // An imported or transposed pitch can outlive its old
                                // editor layout. Resolution reports it as unassigned
                                // instead of corrupting or discarding the MIDI note.
                            }
                            finite_nonnegative(note.start_beat, "Note start")?;
                            finite_positive(note.length_beats, "Note length")?;
                            if !note.velocity.is_finite() || !(0.0..=1.0).contains(&note.velocity) {
                                return Err("Note velocity must be between 0 and 1".into());
                            }
                        }
                    }
                }
            }
        }
        for chord in &self.harmony {
            if !ids.insert(chord.id) {
                return Err("Duplicate chord annotation identifier".into());
            }
            if chord.name.trim().is_empty() {
                return Err("Chord annotation needs a label".into());
            }
            finite_nonnegative(chord.start_beat, "Chord start")?;
            finite_positive(chord.length_beats, "Chord length")?;
            if let Some(data) = &chord.chord {
                data.validate()?;
                if data.name() != chord.name {
                    return Err("Chord label and generated voicing disagree; clear or update its typed chord".into());
                }
            }
        }
        self.harmony_generation.validate()?;
        self.bass_generation.validate()?;
        if self.bass_generation.reference_source.is_some_and(|source| {
            !self.tracks.iter().any(|track| {
                track.kind == TrackKind::Idea
                    && track.clips.iter().any(|clip| {
                        clip.id == source && matches!(clip.content, ClipContent::Audio { .. })
                    })
            })
        }) {
            return Err("Humming reference must be an existing audio clip on an Idea track".into());
        }
        self.rhythm_settings.validate()?;
        self.drum_calibration.validate()?;
        if self.rhythm_settings.source.is_some_and(|source| {
            !self.tracks.iter().any(|track| {
                track.kind == TrackKind::Idea
                    && track.clips.iter().any(|clip| {
                        clip.id == source && matches!(clip.content, ClipContent::Audio { .. })
                    })
            })
        }) {
            return Err("Rhythm source must be an existing audio clip on an Idea track".into());
        }
        if self.rhythm_settings.target.is_some_and(|id| {
            !self
                .tracks
                .iter()
                .any(|track| track.id == id && track.kind == TrackKind::Midi)
        }) {
            return Err("Rhythm target must be an existing MIDI track".into());
        }
        self.cache_settings.validate()?;
        self.mix_settings.validate()?;
        self.master_settings.validate()?;
        if self
            .harmony_generation
            .section
            .is_some_and(|id| !self.sections.iter().any(|section| section.id == id))
        {
            return Err("Harmony generation section no longer exists".into());
        }
        for section in &self.sections {
            if !ids.insert(section.id) {
                return Err("Duplicate song section identifier".into());
            }
            finite_nonnegative(section.start_beat, "Section start")?;
            finite_positive(section.length_beats, "Section length")?;
        }
        crate::song::validate_sections(&self.sections)?;
        let known_buses: Vec<Uuid> = self.routing.buses.iter().map(|bus| bus.id).collect();
        let known_sections: Vec<Uuid> = self.sections.iter().map(|sec| sec.id).collect();
        for track in &self.tracks {
            crate::automation::validate_lanes(
                &track.automation,
                &known_buses,
                &track.effects,
                &known_sections,
                &mut ids,
            )?;
        }
        for bus in &self.routing.buses {
            crate::automation::validate_lanes(
                &bus.automation,
                &known_buses,
                &bus.effects,
                &known_sections,
                &mut ids,
            )?;
        }
        crate::automation::validate_lanes(
            &self.master_automation,
            &known_buses,
            &self.master_effects,
            &known_sections,
            &mut ids,
        )?;
        let mut idea_sources = std::collections::HashSet::new();
        for idea in &self.raw_ideas {
            if !idea_sources.insert(idea.source) {
                return Err("A source clip has duplicate Raw Idea records".into());
            }
            if !self.tracks.iter().any(|track| {
                track.kind == TrackKind::Idea
                    && track.clips.iter().any(|clip| {
                        clip.id == idea.source && matches!(clip.content, ClipContent::Audio { .. })
                    })
            }) {
                return Err("Raw Idea source must be an audio clip on an Idea track".into());
            }
            if idea.settings.section.is_some_and(|section| {
                !self
                    .sections
                    .iter()
                    .any(|candidate| candidate.id == section)
            }) {
                return Err("Raw Idea section no longer exists".into());
            }
            idea.validate()?;
        }
        crate::routing::compile(self)?;
        Ok(())
    }

    pub fn save(&self, path: impl AsRef<Path>) -> Result<(), String> {
        self.validate()?;
        let path = path.as_ref();
        let mut portable = self.clone();
        let directory = absolute_parent(path)?;
        for clip in portable.tracks.iter_mut().flat_map(|t| &mut t.clips) {
            if let ClipContent::Audio { path, .. } = &mut clip.content {
                let source = Path::new(path);
                if source.is_absolute()
                    && let Ok(relative) = source.strip_prefix(&directory)
                {
                    *path = slash_path(relative);
                }
            }
        }
        portable.rebase_raw_idea_signatures(self);
        let bytes = serde_json::to_vec_pretty(&portable)
            .map_err(|e| format!("Cannot serialize project: {e}"))?;
        atomic_write(path, &bytes, true)
    }

    /// Creates a portable copy in another directory. Callers adopt the returned
    /// model only after the destination document has been written successfully.
    pub fn save_as(
        &self,
        path: impl AsRef<Path>,
        source_project_dir: impl AsRef<Path>,
    ) -> Result<Self, String> {
        self.validate()?;
        let path = path.as_ref();
        let destination_dir = absolute_parent(path)?;
        let assets_dir = destination_dir.join("assets").join("audio");
        let mut portable = self.clone();
        let mut copies = std::collections::HashMap::<PathBuf, String>::new();
        let mut created = Vec::new();
        let valid_caches: std::collections::HashSet<Uuid> = self
            .tracks
            .iter()
            .filter(|track| {
                track
                    .render_cache
                    .as_ref()
                    .is_some_and(|cache| cache.signature == self.render_signature(track))
            })
            .map(|track| track.id)
            .collect();
        let result = (|| -> Result<(), String> {
            let mut copy_source = |audio_path: &mut String| -> Result<(), String> {
                let source = Self::resolve_audio_path(audio_path, &source_project_dir);
                let source = fs::canonicalize(&source)
                    .map_err(|e| format!("Missing audio source {}: {e}", source.display()))?;
                if let Some(relative) = copies.get(&source) {
                    *audio_path = relative.clone();
                    return Ok(());
                }
                if let Ok(relative) = source.strip_prefix(&destination_dir) {
                    let relative = slash_path(relative);
                    copies.insert(source, relative.clone());
                    *audio_path = relative;
                    return Ok(());
                }
                fs::create_dir_all(&assets_dir)
                    .map_err(|e| format!("Cannot create asset directory: {e}"))?;
                let file_name = format!("{}.wav", Uuid::new_v4());
                let destination = assets_dir.join(&file_name);
                let mut input = fs::File::open(&source)
                    .map_err(|e| format!("Cannot read audio source: {e}"))?;
                let mut output = fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&destination)
                    .map_err(|e| format!("Cannot create copied audio asset: {e}"))?;
                created.push(destination);
                std::io::copy(&mut input, &mut output)
                    .and_then(|_| output.sync_all())
                    .map_err(|e| format!("Cannot copy audio source: {e}"))?;
                let relative = format!("assets/audio/{file_name}");
                copies.insert(source, relative.clone());
                *audio_path = relative;
                Ok(())
            };
            for clip in portable.tracks.iter_mut().flat_map(|track| &mut track.clips) {
                if let ClipContent::Audio { path, .. } = &mut clip.content {
                    copy_source(path)?;
                }
                if let Some(source) = &mut clip.warp_source {
                    copy_source(&mut source.path)?;
                }
            }
            for track in &mut portable.tracks {
                if !valid_caches.contains(&track.id) {
                    track.render_cache = None;
                    continue;
                }
                let Some(cache) = &track.render_cache else {
                    continue;
                };
                let source = Self::resolve_audio_path(&cache.path, &source_project_dir);
                let Ok(source) = fs::canonicalize(source) else {
                    track.render_cache = None;
                    continue;
                };
                let relative = if let Some(relative) = copies.get(&source) {
                    relative.clone()
                } else if let Ok(relative) = source.strip_prefix(&destination_dir) {
                    slash_path(relative)
                } else {
                    fs::create_dir_all(&assets_dir)
                        .map_err(|e| format!("Cannot create rendered asset directory: {e}"))?;
                    let name = format!("render-{}.wav", Uuid::new_v4());
                    let destination = assets_dir.join(&name);
                    let mut input = fs::File::open(&source)
                        .map_err(|e| format!("Cannot read rendered cache: {e}"))?;
                    let mut output = fs::OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(&destination)
                        .map_err(|e| format!("Cannot copy rendered cache: {e}"))?;
                    created.push(destination);
                    std::io::copy(&mut input, &mut output)
                        .and_then(|_| output.sync_all())
                        .map_err(|e| format!("Cannot copy rendered cache: {e}"))?;
                    format!("assets/audio/{name}")
                };
                copies.insert(source, relative.clone());
                if let Some(cache) = &mut track.render_cache {
                    cache.path = relative;
                }
            }
            // A shared drum cache depends on its child lanes as well as the
            // source instrument. Recompute after all copied paths settle so
            // Save As retains the same project-aware validity contract.
            let signatures: Vec<_> = portable
                .tracks
                .iter()
                .filter(|track| track.render_cache.is_some())
                .map(|track| (track.id, portable.render_signature(track)))
                .collect();
            for (id, signature) in signatures {
                if let Some(cache) = &mut portable.find_track_mut(id).unwrap().render_cache {
                    cache.signature = signature;
                }
            }
            for track in &mut portable.tracks {
                let original_track = self.find_track(track.id);
                let mut retained = Vec::new();
                for mut rc in std::mem::take(&mut track.region_caches) {
                    let is_valid = original_track.is_some_and(|orig| {
                        rc.signature
                            == self.region_render_signature(
                                orig,
                                rc.kind,
                                rc.region_id,
                                rc.start_beat,
                                rc.end_beat,
                            )
                    });
                    if !is_valid {
                        continue;
                    }
                    let source = Self::resolve_audio_path(&rc.path, &source_project_dir);
                    let Ok(source) = fs::canonicalize(source) else {
                        continue;
                    };
                    let relative = if let Some(relative) = copies.get(&source) {
                        relative.clone()
                    } else if let Ok(relative) = source.strip_prefix(&destination_dir) {
                        slash_path(relative)
                    } else {
                        fs::create_dir_all(&assets_dir)
                            .map_err(|e| format!("Cannot create rendered asset directory: {e}"))?;
                        let name = format!("render-{}.wav", Uuid::new_v4());
                        let destination = assets_dir.join(&name);
                        let mut input = fs::File::open(&source)
                            .map_err(|e| format!("Cannot read rendered cache: {e}"))?;
                        let mut output = fs::OpenOptions::new()
                            .write(true)
                            .create_new(true)
                            .open(&destination)
                            .map_err(|e| format!("Cannot copy rendered cache: {e}"))?;
                        created.push(destination);
                        std::io::copy(&mut input, &mut output)
                            .and_then(|_| output.sync_all())
                            .map_err(|e| format!("Cannot copy rendered cache: {e}"))?;
                        format!("assets/audio/{name}")
                    };
                    copies.insert(source, relative.clone());
                    rc.path = relative;
                    retained.push(rc);
                }
                track.region_caches = retained;
            }
            let region_sigs: Vec<(Uuid, usize, String)> = portable
                .tracks
                .iter()
                .flat_map(|track| {
                    track.region_caches.iter().enumerate().map(|(idx, rc)| {
                        (
                            track.id,
                            idx,
                            portable.region_render_signature(
                                track,
                                rc.kind,
                                rc.region_id,
                                rc.start_beat,
                                rc.end_beat,
                            ),
                        )
                    })
                })
                .collect();
            for (tid, idx, sig) in region_sigs {
                if let Some(track) = portable.find_track_mut(tid)
                    && let Some(rc) = track.region_caches.get_mut(idx)
                {
                    rc.signature = sig;
                }
            }
            portable.rebase_raw_idea_signatures(self);
            portable.save(path)
        })();
        if let Err(error) = result {
            for asset in created {
                let _ = fs::remove_file(asset);
            }
            return Err(error);
        }
        Ok(portable)
    }

    pub fn load(path: impl AsRef<Path>) -> Result<Self, String> {
        let path = path.as_ref();
        let metadata =
            fs::metadata(path).map_err(|e| format!("Cannot open {}: {e}", path.display()))?;
        if metadata.len() > MAX_PROJECT_BYTES {
            return Err("Project exceeds the 256 MiB document limit".into());
        }
        let bytes = fs::read(path).map_err(|e| format!("Cannot read project: {e}"))?;
        let mut value: serde_json::Value =
            serde_json::from_slice(&bytes).map_err(|e| format!("Invalid project JSON: {e}"))?;
        let object = value
            .as_object_mut()
            .ok_or("Project document must be a JSON object")?;
        let file_version = match object.get("version") {
            Some(value) => value
                .as_u64()
                .ok_or("Project version must be a nonnegative integer")?,
            None => 0,
        };
        if file_version > HOST_INSTRUMENT_PROJECT_VERSION as u64 {
            return Err(format!(
                "This project requires format version {file_version}; supported version is {HOST_INSTRUMENT_PROJECT_VERSION}"
            ));
        }
        // Pre-version drafts use the same musical data; additive fields use defaults.
        if file_version == 0 {
            object.insert("version".into(), PROJECT_VERSION.into());
        }
        let mut project: Self =
            serde_json::from_value(value).map_err(|e| format!("Invalid project structure: {e}"))?;
        project.validate()?;
        crate::external_drum_rack::upgrade_shared_racks(&mut project)?;
        Ok(project)
    }

    pub fn recovery_path(path: impl AsRef<Path>) -> PathBuf {
        append_suffix(path.as_ref(), ".recovery")
    }
    pub fn backup_path(path: impl AsRef<Path>) -> PathBuf {
        append_suffix(path.as_ref(), ".bak")
    }
    pub fn save_recovery(&self, path: impl AsRef<Path>) -> Result<(), String> {
        self.validate()?;
        // Retain a valid earlier checkpoint even if a later autosave gets damaged.
        let recovery = Self::recovery_path(path.as_ref());
        let bytes = serde_json::to_vec(self).map_err(|e| e.to_string())?;
        if let Ok(previous) = fs::read(&recovery) {
            if previous == bytes {
                // Re-stamp only if the primary has been saved since this checkpoint.
                if let (Ok(saved),Ok(checkpoint))=(fs::metadata(path.as_ref()).and_then(|m|m.modified()), fs::metadata(&recovery).and_then(|m|m.modified()))
                    && saved >= checkpoint {
                    return atomic_write(&recovery,&bytes,false);
                }
                return Ok(());
            }
            if serde_json::from_slice::<Self>(&previous).is_ok_and(|p|p.validate().is_ok()) {
                let backup=Self::backup_path(&recovery);
                let modified=fs::metadata(&recovery).and_then(|m|m.modified()).map_err(|e|e.to_string())?;
                atomic_write(&backup, &previous, false)?;
                fs::OpenOptions::new().write(true).open(&backup).and_then(|f|f.set_modified(modified)).map_err(|e|e.to_string())?;
            }
        }
        atomic_write(&recovery, &bytes, false)
    }
    pub fn load_recovery(path: impl AsRef<Path>) -> Result<Self, String> {
        Self::load(Self::recovery_path(path))
    }

    /// Returns a valid autosave newer than an existing primary document.
    /// The caller can offer it without replacing the user's last manual save.
    pub fn newer_recovery(path: impl AsRef<Path>) -> Option<Self> {
        let path = path.as_ref();
        let recovery = Self::recovery_path(path);
        let saved_at = fs::metadata(path).ok()?.modified().ok()?;
        [&recovery, &Self::backup_path(&recovery)].into_iter().find_map(|candidate| {
            (fs::metadata(candidate).ok()?.modified().ok()? > saved_at)
                .then(|| Self::load(candidate).ok()).flatten()
        })
    }

    /// Reads the primary file first; if damaged/missing, tries recovery then backup.
    /// The returned path reports exactly which document was loaded.
    pub fn load_with_recovery(path: impl AsRef<Path>) -> Result<(Self, PathBuf), String> {
        let path = path.as_ref();
        let original_error = match Self::load(path) {
            Ok(p) => return Ok((p, path.to_owned())),
            Err(e) => e,
        };
        for fallback in [Self::recovery_path(path), Self::backup_path(Self::recovery_path(path)), Self::backup_path(path)] {
            if let Ok(project) = Self::load(&fallback) {
                return Ok((project, fallback));
            }
        }
        Err(original_error)
    }

    pub fn resolve_audio_path(path: &str, project_dir: impl AsRef<Path>) -> PathBuf {
        let source = Path::new(path);
        if source.is_absolute() {
            source.to_owned()
        } else {
            project_dir.as_ref().join(source)
        }
    }

    /// Copies imported media into a uniquely named project asset. No existing
    /// source or asset is modified, even if the same file is imported twice.
    pub fn import_wav(
        &mut self,
        path: impl AsRef<Path>,
        track_id: Uuid,
        start_beat: f64,
        project_dir: impl AsRef<Path>,
    ) -> Result<Uuid, String> {
        self.import_audio_asset(path.as_ref(), track_id, start_beat, project_dir.as_ref(), false)
    }

    pub fn import_audio(
        &mut self,
        path: &Path,
        track_id: Uuid,
        start_beat: f64,
        project_dir: &Path,
    ) -> Result<Uuid, String> {
        let mp3 = path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("mp3"));
        self.import_audio_asset(path, track_id, start_beat, project_dir, mp3)
    }

    fn import_audio_asset(
        &mut self,
        path: &Path,
        track_id: Uuid,
        start_beat: f64,
        project_dir: &Path,
        mp3: bool,
    ) -> Result<Uuid, String> {
        finite_nonnegative(start_beat, "Clip start")?;
        let track = self
            .find_track(track_id)
            .ok_or("Select a track before importing audio")?;
        if track.kind == TrackKind::Midi {
            return Err("Select an audio or idea track to import audio".into());
        }
        let wave = if mp3 { None } else { Some(load_wave(path)?) };
        if wave.as_ref().is_some_and(|wave| wave.samples.is_empty()) {
            return Err("WAV source contains no audio frames".into());
        }
        let asset_dir = project_dir.join("assets").join("audio");
        fs::create_dir_all(&asset_dir)
            .map_err(|e| format!("Cannot create audio assets directory: {e}"))?;
        let clip_id = Uuid::new_v4();
        let asset = asset_dir.join(format!("{clip_id}.wav"));
        // create_new makes accidental source overwrite impossible.
        let destination = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&asset)
            .map_err(|e| format!("Cannot create audio asset: {e}"))?;
        let imported = (|| {
            let Some(wave) = wave else {
                crate::mp3::decode_to_wav(path, destination)?;
                return load_wave(&asset);
            };
            let mut destination = destination;
            let mut source =
                fs::File::open(path).map_err(|error| format!("Cannot read audio source: {error}"))?;
            std::io::copy(&mut source, &mut destination)
                .and_then(|_| destination.sync_all())
                .map_err(|error| format!("Cannot copy audio asset: {error}"))?;
            Ok(wave)
        })();
        let wave = imported.inspect_err(|_| { let _ = fs::remove_file(&asset); })?;
        let relative = format!("assets/audio/{clip_id}.wav");
        let clip = Clip {
            id: clip_id,
            name: file_name(path),
            start_beat,
            length_beats: self.advance_beats(start_beat, wave.duration_seconds()) - start_beat,
            source_offset_beats: 0.0,
            locked: false,
            source_clip: None,
            audio_edit: Default::default(),
            warp_source: None,
            midi_controls: Vec::new(),
            content: ClipContent::Audio {
                path: relative,
                peaks: wave.peaks(512),
                source_duration_seconds: wave.duration_seconds(),
            },
        };
        self.find_track_mut(track_id)
            .ok_or("Track no longer exists")?
            .clips
            .push(clip);
        Ok(clip_id)
    }

    /// Adds a finalized capture. Recording writers must choose a fresh filename.
    pub fn add_recorded_audio(
        &mut self,
        path: impl AsRef<Path>,
        track_id: Uuid,
        start_beat: f64,
        role: Option<String>,
    ) -> Result<Uuid, String> {
        self.add_recorded_audio_with_offset(path, track_id, start_beat, role, 0.0)
    }

    /// Apply only a manual residual placement correction; source samples stay intact.
    pub fn add_recorded_audio_with_offset(
        &mut self,
        path: impl AsRef<Path>,
        track_id: Uuid,
        start_beat: f64,
        role: Option<String>,
        offset_ms: f64,
    ) -> Result<Uuid, String> {
        finite_nonnegative(start_beat, "Clip start")?;
        crate::recording_timing::validate_offset(offset_ms)?;
        let track = self
            .find_track(track_id)
            .ok_or("Recording track no longer exists")?;
        if track.kind == TrackKind::Midi {
            return Err("Audio recording needs an audio or idea track".into());
        }
        let path = path.as_ref();
        let wave = load_wave(path)?;
        if wave.samples.is_empty() {
            return Err("Recording contains no audio frames".into());
        }
        let absolute =
            fs::canonicalize(path).map_err(|e| format!("Cannot resolve recording source: {e}"))?;
        let placement = crate::recording_timing::placement(
            &crate::tempo::TempoTimeline::new(self.bpm, &self.tempo_map)?,
            self.bpm,
            start_beat,
            wave.duration_seconds(),
            offset_ms,
        )?;
        let clip = Clip {
            id: Uuid::new_v4(),
            name: file_name(path),
            start_beat: placement.start_beat,
            length_beats: placement.length_beats,
            source_offset_beats: placement.source_offset_beats,
            locked: false,
            source_clip: None,
            audio_edit: Default::default(),
            warp_source: None,
            midi_controls: Vec::new(),
            content: ClipContent::Audio {
                path: slash_path(&absolute),
                peaks: wave.peaks(512),
                source_duration_seconds: wave.duration_seconds(),
            },
        };
        let id = clip.id;
        let track = self
            .find_track_mut(track_id)
            .ok_or("Recording track no longer exists")?;
        if role.is_some() {
            track.role = role;
        }
        track.clips.push(clip);
        Ok(id)
    }

    pub fn import_midi(
        &mut self,
        path: impl AsRef<Path>,
        start_beat: f64,
    ) -> Result<Vec<Uuid>, String> {
        finite_nonnegative(start_beat, "Clip start")?;
        let imported = crate::midi_io::import_file(path)?;
        if imported.tracks.is_empty() {
            return Err("MIDI file contains no note events".into());
        }
        let mut ids = Vec::new();
        for imported_track in imported.tracks {
            let mut track = Track::new(TrackKind::Midi);
            track.name = imported_track.name.clone();
            let mut clip = Clip::midi(
                imported_track.name,
                start_beat,
                imported_track.length_beats,
                imported_track.notes,
            );
            clip.midi_controls = imported_track.controls;
            track.clips.push(clip);
            ids.push(track.id);
            self.tracks.push(track);
        }
        Ok(ids)
    }

    pub fn import_midi_into(
        &mut self,
        path: impl AsRef<Path>,
        track_id: Uuid,
        start_beat: f64,
    ) -> Result<Vec<Uuid>, String> {
        finite_nonnegative(start_beat, "Clip start")?;
        if self.find_track(track_id).ok_or("Select a MIDI track")?.kind != TrackKind::Midi {
            return Err("Select a MIDI track for a MIDI file".into());
        }
        let imported = crate::midi_io::import_file(path)?;
        if imported.tracks.is_empty() {
            return Err("MIDI file contains no note events".into());
        }
        let mut ids = Vec::new();
        let track = self
            .find_track_mut(track_id)
            .ok_or("Track no longer exists")?;
        for source in imported.tracks {
            let mut clip = Clip::midi(source.name, start_beat, source.length_beats, source.notes);
            clip.midi_controls = source.controls;
            ids.push(clip.id);
            track.clips.push(clip);
        }
        track.idea_preview_owner = None;
        Ok(ids)
    }

    pub fn export_midi(&self, path: impl AsRef<Path>) -> Result<(), String> {
        self.validate()?;
        crate::midi_io::export_file(self, path)
    }
}

impl Track {
    pub fn new(kind: TrackKind) -> Self {
        Self {
            id: Uuid::new_v4(),
            name: match kind {
                TrackKind::Audio => "Audio",
                TrackKind::Midi => "MIDI",
                TrackKind::Idea => "Idea",
            }
            .into(),
            kind,
            muted: false,
            solo: false,
            armed: false,
            monitor: false,
            audio_input: (kind != TrackKind::Midi).then_some(AudioInputSource::Mono1),
            effects: Vec::new(),
            gain: 1.0,
            pan: 0.0,
            mix_locks: Default::default(),
            plugin: None,
            host_release: Default::default(),
            external_drum_rack: None,
            external_drum_pad: None,
            external_drum_legacy_plugin: None,
            midi_input_note: None,
            native_instrument: None,
            clips: Vec::new(),
            role: None,
            idea_preview_owner: None,
            generated_part: None,
            render_cache: None,
            auto_freeze_allowed: true,
            string_layout: None,
            automation: Vec::new(),
            region_caches: Vec::new(),
        }
    }

    pub fn has_instrument(&self) -> bool {
        self.plugin.is_some() || self.native_instrument.is_some()
    }

    /// Melodic previews must not send pitches to the known GM percussion kit.
    /// External instruments keep their existing behavior because the host
    /// cannot reliably infer their current sound from the plug-in descriptor.
    pub fn has_pitched_instrument(&self) -> bool {
        self.has_instrument()
            && !matches!(
                self.native_instrument,
                Some(crate::synth::NativeInstrument::Drums(_))
            )
    }

    pub fn instrument_name(&self) -> Option<&str> {
        self.plugin
            .as_ref()
            .map(|plugin| plugin.name.as_str())
            .or_else(|| self.native_instrument.as_ref().map(|native| native.name()))
    }
}

impl Clip {
    pub fn midi(
        name: impl Into<String>,
        start_beat: f64,
        length_beats: f64,
        notes: Vec<Note>,
    ) -> Self {
        Self {
            id: Uuid::new_v4(),
            name: name.into(),
            start_beat,
            length_beats,
            source_offset_beats: 0.0,
            locked: false,
            source_clip: None,
            audio_edit: Default::default(),
            warp_source: None,
            midi_controls: Vec::new(),
            content: ClipContent::Midi { notes },
        }
    }
    pub fn end_beat(&self) -> f64 {
        self.start_beat + self.length_beats
    }
    pub fn audio_source_length_beats(&self, bpm: f64) -> Option<f64> {
        if !bpm.is_finite() || bpm <= 0.0 {
            return None;
        }
        match self.content {
            ClipContent::Audio {
                source_duration_seconds,
                ..
            } if source_duration_seconds > 0.0 => Some(source_duration_seconds * bpm / 60.0),
            _ => None,
        }
    }
    pub fn effective_notes(&self) -> Vec<Note> {
        let ClipContent::Midi { notes } = &self.content else {
            return Vec::new();
        };
        let start = self.source_offset_beats;
        let end = start + self.length_beats;
        notes
            .iter()
            .filter_map(|note| {
                let clipped_start = note.start_beat.max(start);
                let clipped_end = (note.start_beat + note.length_beats).min(end);
                (clipped_end > clipped_start).then_some(Note {
                    pitch: note.pitch,
                    start_beat: clipped_start - start,
                    length_beats: clipped_end - clipped_start,
                    velocity: note.velocity,
                    string_position: note.string_position,
                })
            })
            .collect()
    }
}

pub fn load_wave(path: impl AsRef<Path>) -> Result<WaveData, String> {
    load_wave_window(path.as_ref(), None)
}

pub fn load_wave_window(path: &Path, window: Option<(f64, f64)>) -> Result<WaveData, String> {
    let mut reader = hound::WavReader::open(path)
        .map_err(|e| format!("Cannot read WAV {}: {e}", path.display()))?;
    let spec = reader.spec();
    if spec.channels == 0 || spec.sample_rate == 0 {
        return Err("WAV channels and sample rate must be nonzero".into());
    }
    if spec.channels > 2 {
        return Err(
            "Only mono and stereo WAV files are supported; export a stereo source first".into(),
        );
    }
    let sample_count = if let Some((start, duration)) = window {
        finite_nonnegative(start, "Source offset")?;
        finite_positive(duration, "Clip duration")?;
        let rate = f64::from(spec.sample_rate);
        let first = (start * rate).round() as u32;
        let count = ((duration * rate).round() as u32).min(reader.duration().saturating_sub(first));
        if count == 0 { return Err("Selected audio clip contains no source samples".into()); }
        reader.seek(first).map_err(|e| format!("Cannot seek to selected audio: {e}"))?;
        count as usize * usize::from(spec.channels)
    } else { reader.len() as usize };
    let values: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => {
            if spec.bits_per_sample != 32 {
                return Err("Only 32-bit floating-point WAV is supported".into());
            }
            reader
                .samples::<f32>()
                .take(sample_count)
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| format!("Invalid WAV samples: {e}"))?
        }
        hound::SampleFormat::Int => {
            if spec.bits_per_sample == 0 || spec.bits_per_sample > 32 {
                return Err("Unsupported PCM bit depth".into());
            }
            let scale = (1_u64 << (spec.bits_per_sample - 1)) as f32;
            reader
                .samples::<i32>()
                .take(sample_count)
                .map(|v| v.map(|s| s as f32 / scale))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| format!("Invalid WAV samples: {e}"))?
        }
    };
    if values.iter().any(|v| !v.is_finite()) {
        return Err("WAV contains non-finite samples".into());
    }
    if !values.len().is_multiple_of(spec.channels as usize) {
        return Err("WAV contains an incomplete audio frame".into());
    }
    let samples = if spec.channels == 1 {
        values.into_iter().map(|v| [v, v]).collect()
    } else {
        values.as_chunks::<2>().0.to_vec()
    };
    Ok(WaveData {
        samples,
        sample_rate: spec.sample_rate,
    })
}

fn finite_nonnegative(value: f64, name: &str) -> Result<(), String> {
    if !value.is_finite() || value < 0.0 {
        Err(format!("{name} must be finite and nonnegative"))
    } else {
        Ok(())
    }
}
fn finite_positive(value: f64, name: &str) -> Result<(), String> {
    if !value.is_finite() || value <= 0.0 {
        Err(format!("{name} must be finite and positive"))
    } else {
        Ok(())
    }
}
fn check_gain(value: f32, name: &str) -> Result<(), String> {
    if !value.is_finite() || !(0.0..=16.0).contains(&value) {
        Err(format!("{name} must be between 0 and 16"))
    } else {
        Ok(())
    }
}
fn file_name(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Audio".into())
}
fn slash_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}
fn absolute_parent(path: &Path) -> Result<PathBuf, String> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent).map_err(|e| format!("Cannot create project directory: {e}"))?;
    fs::canonicalize(parent).map_err(|e| format!("Cannot resolve project directory: {e}"))
}
fn append_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(suffix);
    PathBuf::from(name)
}

/// Temp file and fsync preserve the previous document if a write fails. The
/// temp file is kept in the same directory so rename stays on one filesystem.
pub(crate) fn atomic_write(path: &Path, bytes: &[u8], backup: bool) -> Result<(), String> {
    use std::io::Write;
    absolute_parent(path)?;
    let temporary = append_suffix(path, &format!(".{}.tmp", Uuid::new_v4()));
    let result = (|| -> Result<(), String> {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
            .map_err(|e| format!("Cannot create temporary file: {e}"))?;
        file.write_all(bytes)
            .and_then(|_| file.sync_all())
            .map_err(|e| format!("Cannot write document: {e}"))?;
        drop(file);
        if backup && path.is_file() {
            fs::copy(path, append_suffix(path, ".bak"))
                .map_err(|e| format!("Cannot preserve previous project: {e}"))?;
        }
        fs::rename(&temporary, path)
            .map_err(|e| format!("Cannot replace {}: {e}", path.display()))?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

#[cfg(test)]
mod tests {
    #[test]
    fn midi_recording_promotes_idea_preview_atomically_and_preserves_source() {
        use super::{Clip, ClipContent, MidiReplacement, Note, Project, TrackKind};
        let mut project = Project::new();
        let idea = project.add_track(TrackKind::Idea);
        project.find_track_mut(idea).unwrap().clips.push(Clip {
            id: uuid::Uuid::new_v4(),
            name: "Original raw take".into(),
            start_beat: 0.0,
            length_beats: 4.0,
            source_offset_beats: 0.0,
            source_clip: None,
            audio_edit: Default::default(),
            warp_source: None,
            midi_controls: Vec::new(),
            locked: false,
            content: ClipContent::Audio {
                path: "original.wav".into(),
                peaks: vec![0.2],
                source_duration_seconds: 2.0,
            },
        });
        let source = serde_json::to_value(project.find_track(idea).unwrap()).unwrap();
        let preview = project.add_track(TrackKind::Midi);
        project.find_track_mut(preview).unwrap().idea_preview_owner = Some(idea);
        let original = serde_json::to_vec(&project).unwrap();
        let note = Note {
            pitch: 60,
            start_beat: 0.0,
            length_beats: 1.0,
            velocity: 0.7,
            string_position: None,
        };
        let invalid = Note {
            velocity: f32::NAN,
            ..note.clone()
        };
        assert!(
            project
                .replace_midi_takes(vec![MidiReplacement {
                    track: preview,
                    start_beat: 8.0,
                    end_beat: 12.0,
                    controls: vec![],
                    notes: vec![invalid],
                }])
                .is_err()
        );
        assert_eq!(serde_json::to_vec(&project).unwrap(), original);
        let created = project
            .replace_midi_takes(vec![MidiReplacement {
                track: preview,
                start_beat: 8.0,
                end_beat: 12.0,
                controls: vec![],
                notes: vec![note],
            }])
            .unwrap();
        project.validate().unwrap();
        assert!(
            project
                .find_track(preview)
                .unwrap()
                .idea_preview_owner
                .is_none()
        );
        assert_eq!(
            project.find_clip(created[0].1).unwrap().effective_notes()[0].pitch,
            60
        );
        assert_eq!(
            serde_json::to_value(project.find_track(idea).unwrap()).unwrap(),
            source
        );
    }

    #[test]
    fn moving_or_importing_midi_promotes_an_empty_idea_preview() {
        use super::{Clip, Note, Project, TrackKind};
        let mut project = Project::new();
        let idea = project.add_track(TrackKind::Idea);
        let from = project.add_track(TrackKind::Midi);
        let to = project.add_track(TrackKind::Midi);
        project.find_track_mut(to).unwrap().idea_preview_owner = Some(idea);
        let clip = Clip::midi(
            "Move MIDI",
            0.0,
            4.0,
            vec![Note {
                pitch: 60,
                start_beat: 0.0,
                length_beats: 1.0,
                velocity: 0.7,
                string_position: None,
            }],
        );
        let clip_id = clip.id;
        project.find_track_mut(from).unwrap().clips.push(clip);
        project.move_clip(clip_id, to, 4.0).unwrap();
        project.validate().unwrap();
        assert!(project.find_track(to).unwrap().idea_preview_owner.is_none());
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("melody.mid");
        project.export_midi(&file).unwrap();
        project.find_track_mut(from).unwrap().idea_preview_owner = Some(idea);
        project.import_midi_into(&file, from, 8.0).unwrap();
        project.validate().unwrap();
        assert!(
            project
                .find_track(from)
                .unwrap()
                .idea_preview_owner
                .is_none()
        );
        assert_eq!(
            project.find_track(from).unwrap().clips[0].effective_notes()[0].pitch,
            60
        );
    }

    #[test]
    fn idea_preview_ownership_survives_save_data_and_is_pruned_after_apply_or_owner_removal() {
        use super::{Clip, Project, TrackKind};
        let mut project = Project::new();
        let idea = project.add_track(TrackKind::Idea);
        let preview = project.add_track(TrackKind::Midi);
        project.find_track_mut(preview).unwrap().idea_preview_owner = Some(idea);
        project.validate().unwrap();
        let saved = serde_json::to_vec(&project).unwrap();
        let mut restored: Project = serde_json::from_slice(&saved).unwrap();
        assert_eq!(
            restored.find_track(preview).unwrap().idea_preview_owner,
            Some(idea)
        );
        restored
            .find_track_mut(preview)
            .unwrap()
            .clips
            .push(Clip::midi("Applied", 0.0, 4.0, vec![]));
        assert!(restored.validate().is_err());
        restored.prune_raw_ideas();
        assert!(
            restored
                .find_track(preview)
                .unwrap()
                .idea_preview_owner
                .is_none()
        );
        restored.validate().unwrap();
        let mut restored: Project = serde_json::from_slice(&saved).unwrap();
        restored.tracks.retain(|track| track.id != idea);
        assert!(restored.validate().is_err());
        restored.prune_raw_ideas();
        assert!(
            restored
                .find_track(preview)
                .unwrap()
                .idea_preview_owner
                .is_none()
        );
        restored.validate().unwrap();
    }

    #[test]
    fn pitched_instrument_contract_excludes_native_drums_and_preserves_other_sources() {
        let mut track = super::Track::new(super::TrackKind::Midi);
        assert!(!track.has_instrument());
        assert!(!track.has_pitched_instrument());
        track.native_instrument = Some(crate::synth::NativeInstrument::Synth(Default::default()));
        assert!(track.has_instrument());
        assert!(track.has_pitched_instrument());
        track.native_instrument = Some(crate::synth::NativeInstrument::Drums(Default::default()));
        assert!(track.has_instrument());
        assert!(!track.has_pitched_instrument());
        track.native_instrument = None;
        track.plugin = Some(super::PluginRef {
            path: "External.vst3".into(),
            class_id: "00000000000000000000000000000000".into(),
            name: "External instrument".into(),
            state: Vec::new(),
            parameters: Default::default(),
        });
        assert!(track.has_instrument());
        assert!(track.has_pitched_instrument());
    }

    #[test]
    fn legacy_projects_default_new_composition_policy_without_changing_existing_cache_lifetime() {
        let mut project = super::Project::new();
        let id = project.add_track(super::TrackKind::Midi);
        project.find_track_mut(id).unwrap().render_cache = Some(super::TrackRenderCache {
            path: "legacy-render.wav".into(),
            signature: "old signature".into(),
            length_beats: 4.0,
            storage: crate::cache::CacheStorage::Persistent,
        });
        project
            .sections
            .push(super::SongSection::new("Verse", 0.0, 16.0));
        let mut json = serde_json::to_value(&project).unwrap();
        json.as_object_mut().unwrap().remove("bass_generation");
        json.as_object_mut().unwrap().remove("cache_settings");
        let track = json["tracks"][0].as_object_mut().unwrap();
        track.remove("auto_freeze_allowed");
        track
            .get_mut("render_cache")
            .unwrap()
            .as_object_mut()
            .unwrap()
            .remove("storage");
        let section = json["sections"][0].as_object_mut().unwrap();
        section.remove("locked");
        section.remove("design");
        let restored: super::Project = serde_json::from_value(json).unwrap();
        assert!(!restored.cache_settings.enabled);
        assert!(restored.find_track(id).unwrap().auto_freeze_allowed);
        assert_eq!(
            restored
                .find_track(id)
                .unwrap()
                .render_cache
                .as_ref()
                .unwrap()
                .storage,
            crate::cache::CacheStorage::Persistent
        );
        assert_eq!(
            restored.sections[0].design,
            crate::song::SectionDesign::default()
        );
        assert!(!restored.sections[0].locked);
        restored.validate().unwrap();
    }
    fn raw_idea_fixture() -> (Project, Uuid, Uuid) {
        use crate::ideas::{
            DETECTOR_VERSION, IdeaAnalysis, PhraseRange, PitchObservation, RawIdea,
        };
        let mut project = Project::new();
        let track = project.add_track(TrackKind::Idea);
        let source = Uuid::new_v4();
        project.find_track_mut(track).unwrap().role = Some("melody".into());
        project.find_track_mut(track).unwrap().clips.push(Clip {
            id: source,
            name: "Hummed reference".into(),
            start_beat: 8.0,
            length_beats: 4.0,
            source_offset_beats: 0.0,
            locked: false,
            source_clip: None,
            audio_edit: Default::default(),
            warp_source: None,
            midi_controls: Vec::new(),
            content: ClipContent::Audio {
                path: "reference.wav".into(),
                peaks: vec![0.2],
                source_duration_seconds: 2.0,
            },
        });
        let notes = vec![
            Note {
                pitch: 69,
                start_beat: 0.2,
                length_beats: 0.8,
                velocity: 0.7,
                string_position: None,
            },
            Note {
                pitch: 72,
                start_beat: 2.0,
                length_beats: 1.0,
                velocity: 0.6,
                string_position: None,
            },
        ];
        let mut idea = RawIdea::new(source);
        idea.analysis = Some(IdeaAnalysis {
            signature: crate::ideas::source_signature(
                &project,
                project.find_clip(source).unwrap(),
                "melody",
            ),
            detector_version: DETECTOR_VERSION,
            role: "melody".into(),
            source_length_beats: 4.0,
            raw_notes: notes.clone(),
            notes,
            observations: vec![
                PitchObservation {
                    frequency_hz: 440.0,
                    confidence: 0.98,
                },
                PitchObservation {
                    frequency_hz: 523.25,
                    confidence: 0.95,
                },
            ],
            phrases: vec![PhraseRange {
                start_beat: 0.2,
                end_beat: 3.0,
            }],
            confidence: 0.97,
            warnings: vec!["Review octave choices".into()],
        });
        project.raw_ideas.push(idea);
        (project, track, source)
    }

    #[test]
    fn raw_ideas_survive_save_recovery_and_legacy_defaults() {
        let directory = tempfile::tempdir().unwrap();
        let (mut project, track, source) = raw_idea_fixture();
        let section = SongSection {
            id: Uuid::new_v4(),
            name: "Verse".into(),
            start_beat: 8.0,
            length_beats: 8.0,
            locked: false,
            design: Default::default(),
        };
        project.raw_idea_mut(source).unwrap().settings.section = Some(section.id);
        project.raw_idea_mut(source).unwrap().settings.strength =
            crate::ideas::InterpretationStrength::Balanced;
        project.raw_idea_mut(source).unwrap().settings.locked = true;
        project.raw_idea_mut(source).unwrap().settings.lock_pitch = true;
        project.raw_idea_mut(source).unwrap().settings.lock_rhythm = true;
        project.sections.push(section);
        let original_source =
            serde_json::to_string(&project.find_track(track).unwrap().clips).unwrap();
        let path = directory.path().join("session.json");
        project.save(&path).unwrap();
        project.save_recovery(&path).unwrap();
        assert_eq!(Project::load(&path).unwrap().raw_ideas, project.raw_ideas);
        assert_eq!(
            Project::load_recovery(&path).unwrap().raw_ideas,
            project.raw_ideas
        );
        assert_eq!(
            serde_json::to_string(&project.find_track(track).unwrap().clips).unwrap(),
            original_source
        );
        let mut legacy = serde_json::to_value(&project).unwrap();
        legacy.as_object_mut().unwrap().remove("raw_ideas");
        let legacy: Project = serde_json::from_value(legacy).unwrap();
        assert!(legacy.raw_ideas.is_empty());
        legacy.validate().unwrap();
    }

    #[test]
    fn raw_idea_references_follow_transfers_and_prune_deleted_sources_and_sections() {
        let (mut project, track, source) = raw_idea_fixture();
        let section = Uuid::new_v4();
        project.sections.push(SongSection {
            id: section,
            name: "Verse".into(),
            start_beat: 8.0,
            length_beats: 8.0,
            locked: false,
            design: Default::default(),
        });
        project.raw_idea_mut(source).unwrap().settings.section = Some(section);
        let interpretation = project.raw_idea(source).unwrap().analysis.clone();
        project.sections.clear();
        project.prune_raw_ideas();
        assert_eq!(project.raw_idea(source).unwrap().settings.section, None);
        assert_eq!(project.raw_idea(source).unwrap().analysis, interpretation);
        let other = project.add_track(TrackKind::Idea);
        project.move_clip(source, other, 16.0).unwrap();
        assert!(project.find_track(track).unwrap().clips.is_empty());
        assert_eq!(project.raw_idea(source).unwrap().analysis, interpretation);
        project.validate().unwrap();
        let audio = project.add_track(TrackKind::Audio);
        project.move_clip(source, audio, 20.0).unwrap();
        assert!(project.raw_ideas.is_empty());
        project.validate().unwrap();
        project.remove_clip(source).unwrap();
        assert!(project.find_clip(source).is_none());
        let (mut project, _, source) = raw_idea_fixture();
        project.remove_clip(source).unwrap();
        assert!(project.raw_ideas.is_empty());
    }

    #[test]
    fn trimmed_source_keeps_a_savable_stale_interpretation_snapshot() {
        let (mut project, _, source) = raw_idea_fixture();
        let saved = project.raw_idea(source).unwrap().analysis.clone();
        project.find_clip_mut(source).unwrap().length_beats = 0.5;
        project.validate().unwrap();
        let analysis = project.raw_idea(source).unwrap().analysis.as_ref().unwrap();
        assert_ne!(
            analysis.signature,
            crate::ideas::source_signature(&project, project.find_clip(source).unwrap(), "melody")
        );
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("trimmed.json");
        project.save(&path).unwrap();
        assert_eq!(
            Project::load(path)
                .unwrap()
                .raw_idea(source)
                .unwrap()
                .analysis,
            saved
        );
    }

    #[test]
    fn portable_raw_ideas_rebase_only_current_analysis_and_preserve_audio_bytes() {
        let original = tempfile::tempdir().unwrap();
        let destination = tempfile::tempdir().unwrap();
        let audio = original.path().join("reference.wav");
        let mut writer = hound::WavWriter::create(
            &audio,
            hound::WavSpec {
                channels: 1,
                sample_rate: 8000,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )
        .unwrap();
        for index in 0..16000 {
            writer.write_sample(((index % 200) * 80) as i16).unwrap();
        }
        writer.finalize().unwrap();
        let bytes = fs::read(&audio).unwrap();
        let (mut project, track, source) = raw_idea_fixture();
        if let ClipContent::Audio { path, .. } = &mut project.find_clip_mut(source).unwrap().content
        {
            *path = audio.to_string_lossy().into_owned();
        }
        let signature =
            crate::ideas::source_signature(&project, project.find_clip(source).unwrap(), "melody");
        project
            .raw_idea_mut(source)
            .unwrap()
            .analysis
            .as_mut()
            .unwrap()
            .signature = signature;
        let mut other_clip = project.find_clip(source).unwrap().clone();
        other_clip.id = Uuid::new_v4();
        let other_source = other_clip.id;
        project
            .find_track_mut(track)
            .unwrap()
            .clips
            .push(other_clip);
        let mut stale = project.raw_idea(source).unwrap().clone();
        stale.source = other_source;
        stale.analysis.as_mut().unwrap().signature = "stale-source".into();
        project.raw_ideas.push(stale);
        let path = destination.path().join("portable.json");
        let portable = project.save_as(&path, original.path()).unwrap();
        let reloaded = Project::load(path).unwrap();
        assert_eq!(portable.raw_ideas, reloaded.raw_ideas);
        assert_eq!(
            reloaded
                .raw_idea(source)
                .unwrap()
                .analysis
                .as_ref()
                .unwrap()
                .signature,
            crate::ideas::source_signature(
                &reloaded,
                reloaded.find_clip(source).unwrap(),
                "melody"
            )
        );
        assert_eq!(
            reloaded
                .raw_idea(other_source)
                .unwrap()
                .analysis
                .as_ref()
                .unwrap()
                .signature,
            "stale-source"
        );
        let ClipContent::Audio { path, .. } = &reloaded.find_clip(source).unwrap().content else {
            panic!("Audio source missing");
        };
        assert_eq!(
            fs::read(Project::resolve_audio_path(path, destination.path())).unwrap(),
            bytes
        );
        assert_eq!(fs::read(&audio).unwrap(), bytes);
    }

    #[test]
    fn effect_chains_survive_save_recovery_and_legacy_projects_remain_dry() {
        use crate::effects::{AudioEffect, EffectKind, EffectSettings};
        let directory = tempfile::tempdir().unwrap();
        let mut project = Project::new();
        let id = project.add_track(TrackKind::Audio);
        let source_signature = project.render_signature(project.find_track(id).unwrap());
        project.find_track_mut(id).unwrap().effects = vec![
            AudioEffect::new(EffectKind::Eq),
            AudioEffect::new(EffectKind::Reverb),
        ];
        project.master_effects = vec![
            AudioEffect::new(EffectKind::Compressor),
            AudioEffect::new(EffectKind::Limiter),
        ];
        assert_eq!(
            source_signature,
            project.render_signature(project.find_track(id).unwrap()),
            "Pre-effect freeze caches remain usable after FX edits"
        );
        let path = directory.path().join("effects.noctave.json");
        project.save(&path).unwrap();
        project.save_recovery(&path).unwrap();
        for restored in [
            Project::load(&path).unwrap(),
            Project::load_recovery(&path).unwrap(),
        ] {
            assert_eq!(restored.master_effects, project.master_effects);
            assert_eq!(
                restored.find_track(id).unwrap().effects,
                project.find_track(id).unwrap().effects
            );
        }
        let mut legacy = serde_json::to_value(&project).unwrap();
        legacy.as_object_mut().unwrap().remove("master_effects");
        legacy["tracks"][0]
            .as_object_mut()
            .unwrap()
            .remove("effects");
        let restored: Project = serde_json::from_value(legacy).unwrap();
        restored.validate().unwrap();
        assert!(restored.master_effects.is_empty() && restored.tracks[0].effects.is_empty());
        project.master_effects[0].settings = EffectSettings::Gain { gain_db: f32::NAN };
        assert!(project.validate().is_err());
    }
    use super::*;

    #[test]
    fn replacement_take_removes_entire_overlapping_clips_and_keeps_other_sources() {
        let mut project = Project::new();
        let id = project.add_track(TrackKind::Midi);
        let mut before = Clip::midi(
            "Before",
            0.0,
            2.0,
            vec![Note {
                pitch: 48,
                start_beat: 1.0,
                length_beats: 2.0,
                velocity: 0.4,
                string_position: None,
            }],
        );
        before.source_offset_beats = 1.0;
        before.source_clip = Some(Uuid::new_v4());
        let before_json = serde_json::to_string(&before).unwrap();
        let old = Clip::midi(
            "Long previous take",
            2.0,
            10.0,
            vec![Note {
                pitch: 60,
                start_beat: 0.0,
                length_beats: 10.0,
                velocity: 0.5,
                string_position: None,
            }],
        );
        let old_id = old.id;
        let after = Clip::midi("Later section", 16.0, 4.0, vec![]);
        let after_json = serde_json::to_string(&after).unwrap();
        project.find_track_mut(id).unwrap().clips = vec![before.clone(), old, after.clone()];
        let created = project
            .replace_midi_takes(vec![MidiReplacement {
                track: id,
                start_beat: 4.0,
                end_beat: 5.0,
                controls: vec![],
                notes: vec![Note {
                    pitch: 67,
                    start_beat: 0.0,
                    length_beats: 0.5,
                    velocity: 0.3,
                    string_position: None,
                }],
            }])
            .unwrap();
        assert_eq!(project.find_track(id).unwrap().clips.len(), 3);
        assert!(
            project.find_clip(old_id).is_none(),
            "The old longer take's tail would replay after the new take"
        );
        assert_eq!(
            serde_json::to_string(project.find_clip(before.id).unwrap()).unwrap(),
            before_json
        );
        assert_eq!(
            serde_json::to_string(project.find_clip(after.id).unwrap()).unwrap(),
            after_json
        );
        assert_eq!(
            project.find_clip(created[0].1).unwrap().effective_notes()[0].pitch,
            67
        );
        project.validate().unwrap();
    }

    #[test]
    fn replacement_is_atomic_when_another_recording_track_has_a_locked_clip() {
        let mut project = Project::new();
        let a = project.add_track(TrackKind::Midi);
        let b = project.add_track(TrackKind::Midi);
        project
            .find_track_mut(a)
            .unwrap()
            .clips
            .push(Clip::midi("Keep A", 0.0, 8.0, vec![]));
        let mut protected = Clip::midi("Locked B", 0.0, 8.0, vec![]);
        protected.locked = true;
        project.find_track_mut(b).unwrap().clips.push(protected);
        let original = serde_json::to_string(&project).unwrap();
        let replacements = [a, b]
            .into_iter()
            .map(|track| MidiReplacement {
                track,
                start_beat: 0.0,
                end_beat: 2.0,
                controls: vec![],
                notes: vec![],
            })
            .collect();
        assert!(
            project
                .replace_midi_takes(replacements)
                .unwrap_err()
                .contains("Unlock")
        );
        assert_eq!(serde_json::to_string(&project).unwrap(), original);
    }
    #[test]
    fn chord_annotations_round_trip_and_legacy_projects_default_to_empty_lane() {
        let mut project = Project::new();
        project.harmony.push(HarmonyEvent {
            id: Uuid::new_v4(),
            name: "Dmaj7".into(),
            start_beat: 4.0,
            length_beats: 8.0,
            locked: false,
            chord: None,
        });
        project.validate().unwrap();
        let encoded = serde_json::to_vec(&project).unwrap();
        let loaded: Project = serde_json::from_slice(&encoded).unwrap();
        assert_eq!(loaded.harmony[0].id, project.harmony[0].id);
        assert_eq!(loaded.harmony[0].name, "Dmaj7");
        assert_eq!(loaded.duration_beats(), 12.0);
        let mut old = serde_json::to_value(&project).unwrap();
        old.as_object_mut().unwrap().remove("harmony");
        assert!(
            serde_json::from_value::<Project>(old)
                .unwrap()
                .harmony
                .is_empty()
        );
        project.harmony[0].length_beats = 0.0;
        assert!(project.validate().is_err());
        project.harmony[0].length_beats = 8.0;
        project.harmony[0].id = project.id;
        assert!(project.validate().is_err());
    }

    #[test]
    fn shared_drum_duration_follows_lane_patterns_without_extending_from_archived_source() {
        let mut project = Project::new();
        let source = project.add_track(TrackKind::Midi);
        let track = project.find_track_mut(source).unwrap();
        track.plugin = Some(PluginRef {
            path: "MT.vst3".into(),
            class_id: crate::external_drum_rack::MT_CLASS_ID.into(),
            name: "MT-PowerDrumKit".into(),
            state: vec![7, 6, 5],
            parameters: Default::default(),
        });
        let mut hit = note();
        hit.pitch = 36;
        track.clips.push(Clip::midi(
            "Original full arrangement",
            0.0,
            64.0,
            vec![hit],
        ));
        crate::external_drum_rack::create(&mut project, source).unwrap();
        let archive = serde_json::to_vec(&project.find_track(source).unwrap().clips).unwrap();
        assert_eq!(project.playback_clip_end_beats(), 64.0);
        for lane in project
            .tracks
            .iter_mut()
            .filter(|track| track.external_drum_pad.is_some())
        {
            for clip in &mut lane.clips {
                clip.start_beat = 2.0;
                clip.length_beats = 3.0;
            }
        }
        assert_eq!(project.playback_clip_end_beats(), 5.0);
        assert_eq!(project.duration_beats(), 5.0);
        for lane in project
            .tracks
            .iter_mut()
            .filter(|track| track.external_drum_pad.is_some())
        {
            lane.clips.clear();
        }
        assert_eq!(project.playback_clip_end_beats(), 0.0);
        assert_eq!(project.duration_beats(), 0.0);
        assert_eq!(
            serde_json::to_vec(&project.find_track(source).unwrap().clips).unwrap(),
            archive
        );
        project
            .find_track_mut(source)
            .unwrap()
            .external_drum_rack
            .as_mut()
            .unwrap()
            .enabled = false;
        assert_eq!(project.playback_clip_end_beats(), 64.0);
        let child = project
            .find_track(source)
            .unwrap()
            .external_drum_rack
            .as_ref()
            .unwrap()
            .bindings[0]
            .track_id;
        project
            .find_track_mut(child)
            .unwrap()
            .clips
            .push(Clip::midi("Inactive lane", 0.0, 128.0, vec![note()]));
        assert_eq!(project.playback_clip_end_beats(), 64.0);
        // Enabled metadata is inactive when its MT source no longer exists.
        // Hidden owned lane edits must not extend the archive's song duration.
        let original_plugin = project.find_track(source).unwrap().plugin.clone();
        let mut replacement = original_plugin.clone().unwrap();
        replacement.class_id = "00000000000000000000000000000000".into();
        project
            .find_track_mut(source)
            .unwrap()
            .external_drum_rack
            .as_mut()
            .unwrap()
            .enabled = true;
        for plugin in [None, Some(replacement)] {
            project.find_track_mut(source).unwrap().plugin = plugin;
            assert_eq!(project.playback_clip_end_beats(), 64.0);
            assert_eq!(project.duration_beats(), 64.0);
        }
        project.find_track_mut(source).unwrap().plugin = original_plugin;
        project
            .find_track_mut(source)
            .unwrap()
            .external_drum_rack
            .as_mut()
            .unwrap()
            .enabled = false;
        // Replacing the child makes it independent; its clip must stay part of
        // the song extent rather than being silently treated as an owned copy.
        project.find_track_mut(child).unwrap().plugin = Some(PluginRef {
            path: "Other.vst3".into(),
            class_id: "00000000000000000000000000000000".into(),
            name: "Independent".into(),
            state: Vec::new(),
            parameters: Default::default(),
        });
        assert_eq!(project.playback_clip_end_beats(), 128.0);
        project.find_track_mut(child).unwrap().muted = true;
        assert_eq!(project.duration_beats(), 128.0);
    }
    #[test]
    fn harmony_settings_typed_locks_and_midi_references_round_trip_with_legacy_defaults() {
        let mut project = Project::new();
        project.harmony_generation.seed = u64::MAX - 7;
        let track = project.add_track(TrackKind::Midi);
        let clip = Clip::midi("Reference", 0.0, 4.0, Vec::new());
        project.harmony_generation.source_ids.push(clip.id);
        project.find_track_mut(track).unwrap().clips.push(clip);
        project.harmony.push(HarmonyEvent {
            id: Uuid::new_v4(),
            name: "Dm7".into(),
            start_beat: 0.0,
            length_beats: 4.0,
            locked: true,
            chord: Some(crate::harmony::parse_chord("Dm7").unwrap()),
        });
        project.prune_raw_ideas();
        assert_eq!(project.harmony_generation.source_ids.len(), 1);
        project.validate().unwrap();
        let json = serde_json::to_value(&project).unwrap();
        let loaded: Project = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(loaded.harmony_generation, project.harmony_generation);
        assert_eq!(loaded.harmony, project.harmony);
        let mut legacy = json;
        legacy.as_object_mut().unwrap().remove("harmony_generation");
        for chord in legacy["harmony"].as_array_mut().unwrap() {
            chord.as_object_mut().unwrap().remove("locked");
            chord.as_object_mut().unwrap().remove("chord");
        }
        let legacy: Project = serde_json::from_value(legacy).unwrap();
        legacy.validate().unwrap();
        assert_eq!(
            legacy.harmony_generation,
            crate::harmony::HarmonySettings::default()
        );
        assert!(!legacy.harmony[0].locked && legacy.harmony[0].chord.is_none());
        project.harmony[0].name = "C".into();
        assert!(project.validate().is_err());
    }
    fn temp_directory() -> PathBuf {
        let path = std::env::temp_dir().join(format!("noctave-model-{}", Uuid::new_v4()));
        fs::create_dir_all(&path).unwrap();
        path
    }
    fn note() -> Note {
        Note {
            pitch: 60,
            start_beat: 0.0,
            length_beats: 4.0,
            velocity: 0.8,
            string_position: None,
        }
    }

    #[test]
    fn string_choices_survive_save_recovery_trim_and_project_cloning() {
        let dir = temp_directory();
        let path = dir.join("strings.noctave.json");
        let mut project = Project::new();
        let id = project.add_track(TrackKind::Midi);
        let track = project.find_track_mut(id).unwrap();
        track.string_layout = Some(StringLayout {
            tuning: vec![40, 45, 50, 55, 59, 64],
            max_fret: 24,
        });
        let mut authored = note();
        authored.pitch = 64;
        authored.string_position = Some(StringPosition {
            string: 0,
            fret: 24,
        });
        let clip = Clip::midi("Authored fingering", 0.0, 4.0, vec![authored]);
        let clip_id = clip.id;
        track.clips.push(clip);
        let undo_snapshot = project.clone();
        project.trim_clip(clip_id, 1.0, 2.0).unwrap();
        project.save(&path).unwrap();
        project.save_recovery(&path).unwrap();
        for loaded in [
            Project::load(&path).unwrap(),
            Project::load_recovery(&path).unwrap(),
        ] {
            assert_eq!(
                loaded.tracks[0]
                    .string_layout
                    .as_ref()
                    .unwrap()
                    .tuning
                    .len(),
                6
            );
            assert_eq!(
                loaded.tracks[0].clips[0].effective_notes()[0].string_position,
                Some(StringPosition {
                    string: 0,
                    fret: 24
                })
            );
        }
        assert_eq!(undo_snapshot.tracks[0].clips[0].length_beats, 4.0);
        assert_eq!(
            undo_snapshot.tracks[0].clips[0].effective_notes()[0].string_position,
            Some(StringPosition {
                string: 0,
                fret: 24
            })
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn old_projects_have_no_string_editor_and_invalid_layouts_are_rejected() {
        let mut project = Project::new();
        let id = project.add_track(TrackKind::Midi);
        let mut old = serde_json::to_value(&project).unwrap();
        old["tracks"][0]
            .as_object_mut()
            .unwrap()
            .remove("string_layout");
        let old: Project = serde_json::from_value(old).unwrap();
        assert!(old.tracks[0].string_layout.is_none());
        project.find_track_mut(id).unwrap().string_layout = Some(StringLayout {
            tuning: vec![],
            max_fret: 24,
        });
        assert!(project.validate().is_err());
    }

    #[test]
    fn changed_tuning_and_transposed_pitches_leave_stale_fingerings_readable() {
        let dir = temp_directory();
        let path = dir.join("retuned.noctave.json");
        let mut project = Project::new();
        let id = project.add_track(TrackKind::Midi);
        let track = project.find_track_mut(id).unwrap();
        let layout = StringLayout {
            tuning: vec![23, 28, 33, 38, 43],
            max_fret: 24,
        };
        track.string_layout = Some(layout.clone());
        let notes = vec![
            Note {
                pitch: 64,
                start_beat: 0.0,
                length_beats: 1.0,
                velocity: 0.4,
                string_position: Some(StringPosition { string: 6, fret: 2 }),
            },
            Note {
                pitch: 100,
                start_beat: 1.0,
                length_beats: 1.0,
                velocity: 0.6,
                string_position: Some(StringPosition { string: 1, fret: 4 }),
            },
        ];
        track
            .clips
            .push(Clip::midi("Retuned", 0.0, 4.0, notes.clone()));
        project.validate().unwrap();
        project.save(&path).unwrap();
        let loaded = Project::load(&path).unwrap();
        let actual = loaded.tracks[0].clips[0].effective_notes();
        assert_eq!(actual, notes);
        let resolved = layout.resolved_positions(&actual);
        assert_eq!(
            resolved[0],
            Some(StringPosition {
                string: 4,
                fret: 21
            })
        );
        assert_eq!(resolved[1], None);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn fingering_only_changes_keep_frozen_audio_but_changed_pitch_invalidates_it() {
        use std::hash::{Hash, Hasher};
        let mut track = Track::new(TrackKind::Midi);
        let mut source_note = note();
        source_note.pitch = 64;
        track
            .clips
            .push(Clip::midi("Same pitch", 0.0, 4.0, vec![source_note]));
        let legacy_bytes =
            serde_json::to_vec(&(&track.clips, &track.plugin, 120.0, [4_u8, 4])).unwrap();
        let mut legacy_hash = std::collections::hash_map::DefaultHasher::new();
        legacy_bytes.hash(&mut legacy_hash);
        let legacy_signature = format!("v1-{:016x}", legacy_hash.finish());
        let signature = render_signature(&track, 120.0, [4, 4]);
        assert_eq!(signature, legacy_signature);
        track.render_cache = Some(TrackRenderCache {
            path: "assets/audio/frozen.wav".into(),
            signature: signature.clone(),
            length_beats: 4.0,
            storage: crate::cache::CacheStorage::Persistent,
        });
        if let ClipContent::Midi { notes } = &mut track.clips[0].content {
            notes[0].string_position = Some(StringPosition {
                string: 0,
                fret: 24,
            });
        }
        assert_eq!(render_signature(&track, 120.0, [4, 4]), signature);
        if let ClipContent::Midi { notes } = &mut track.clips[0].content {
            notes[0].string_position = Some(StringPosition { string: 5, fret: 0 });
        }
        assert_eq!(
            render_signature(&track, 120.0, [4, 4]),
            track.render_cache.as_ref().unwrap().signature
        );
        if let ClipContent::Midi { notes } = &mut track.clips[0].content {
            // Changing a fret musically updates its sounding MIDI pitch too.
            notes[0].pitch = 65;
            notes[0].string_position = Some(StringPosition { string: 5, fret: 1 });
        }
        assert_ne!(render_signature(&track, 120.0, [4, 4]), signature);
    }

    #[test]
    fn serialization_preserves_ids_and_migrates_unversioned_documents() {
        let dir = temp_directory();
        let path = dir.join("session.noctave");
        let mut project = Project::new();
        let id = project.add_track(TrackKind::Midi);
        project
            .find_track_mut(id)
            .unwrap()
            .clips
            .push(Clip::midi("Take", 2.0, 4.0, vec![note()]));
        project.save(&path).unwrap();
        let loaded = Project::load(&path).unwrap();
        assert_eq!(loaded.id, project.id);
        assert_eq!(loaded.tracks[0].clips[0].id, project.tracks[0].clips[0].id);
        let mut draft = serde_json::to_value(&project).unwrap();
        draft.as_object_mut().unwrap().remove("version");
        fs::write(&path, serde_json::to_vec(&draft).unwrap()).unwrap();
        assert_eq!(Project::load(&path).unwrap().version, PROJECT_VERSION);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn independent_audio_input_sources_survive_save_recovery_and_undo_snapshots() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("sources.noctave");
        let mut project = Project::new();
        let microphone = project.add_track(TrackKind::Audio);
        let guitar = project.add_track(TrackKind::Audio);
        let stereo = project.add_track(TrackKind::Idea);
        let midi = project.add_track(TrackKind::Midi);
        project.find_track_mut(guitar).unwrap().audio_input = Some(AudioInputSource::Mono2);
        project.find_track_mut(stereo).unwrap().audio_input = Some(AudioInputSource::Stereo);
        project.save(&path).unwrap();
        project.save_recovery(&path).unwrap();
        let undo_snapshot = project.clone();
        project.find_track_mut(guitar).unwrap().audio_input = Some(AudioInputSource::Mono1);
        for restored in [
            Project::load(&path).unwrap(),
            Project::load_recovery(&path).unwrap(),
            undo_snapshot,
        ] {
            assert_eq!(
                restored.find_track(microphone).unwrap().audio_input,
                Some(AudioInputSource::Mono1)
            );
            assert_eq!(
                restored.find_track(guitar).unwrap().audio_input,
                Some(AudioInputSource::Mono2)
            );
            assert_eq!(
                restored.find_track(stereo).unwrap().audio_input,
                Some(AudioInputSource::Stereo)
            );
            assert_eq!(restored.find_track(midi).unwrap().audio_input, None);
            assert_eq!(restored.version, PROJECT_VERSION);
        }
    }

    #[test]
    fn legacy_audio_tracks_keep_an_unresolved_source_for_app_migration() {
        let mut project = Project::new();
        project.add_track(TrackKind::Audio);
        project.add_track(TrackKind::Idea);
        project.add_track(TrackKind::Midi);
        let mut legacy = serde_json::to_value(&project).unwrap();
        for track in legacy["tracks"].as_array_mut().unwrap() {
            track.as_object_mut().unwrap().remove("audio_input");
        }
        let restored: Project = serde_json::from_value(legacy).unwrap();
        restored.validate().unwrap();
        assert!(
            restored
                .tracks
                .iter()
                .all(|track| track.audio_input.is_none())
        );
        assert_eq!(restored.version, PROJECT_VERSION);
    }

    #[test]
    fn audio_source_edits_route_quiet_input_without_invalidating_existing_clips() {
        let mut track = Track::new(TrackKind::Audio);
        let signature = render_signature(&track, 120.0, [4, 4]);
        track.audio_input = Some(AudioInputSource::Mono2);
        assert_eq!(render_signature(&track, 120.0, [4, 4]), signature);
        assert_eq!(
            AudioInputSource::Mono1.route_raw_samples([0.3, 1e-7]),
            [0.3; 2]
        );
        assert_eq!(
            AudioInputSource::Mono2.route_raw_samples([0.3, 1e-7]),
            [1e-7; 2]
        );
        assert_eq!(
            AudioInputSource::Stereo.route_raw_samples([0.3, 1e-7]),
            [0.3, 1e-7]
        );
        assert_eq!(AudioInputSource::Mono2.channels(), 1);
        assert_eq!(AudioInputSource::Stereo.channels(), 2);
        assert!(AudioInputSource::Mono1.is_available(1));
        assert!(!AudioInputSource::Mono2.is_available(1));
        assert!(!AudioInputSource::Stereo.is_available(1));
        assert!(AudioInputSource::Stereo.is_available(2));
    }

    #[test]
    fn split_and_trim_preserve_source_notes_and_use_offsets() {
        let mut project = Project::new();
        let track = project.add_track(TrackKind::Midi);
        let clip = Clip::midi("Original", 8.0, 4.0, vec![note()]);
        let id = clip.id;
        project.find_track_mut(track).unwrap().clips.push(clip);
        let right = project.split_clip(id, 10.0).unwrap();
        assert_eq!(project.find_clip(id).unwrap().length_beats, 2.0);
        let split = project.find_clip(right).unwrap();
        assert_eq!(split.source_offset_beats, 2.0);
        assert_eq!(split.effective_notes()[0].length_beats, 2.0);
        project.trim_clip(right, 11.0, 1.0).unwrap();
        let trimmed = project.find_clip(right).unwrap();
        assert_eq!(trimmed.source_offset_beats, 3.0);
        assert_eq!(trimmed.effective_notes()[0].start_beat, 0.0);
        let ClipContent::Midi { notes } = &trimmed.content else {
            panic!()
        };
        assert_eq!(notes[0].length_beats, 4.0);
        project.find_clip_mut(id).unwrap().locked = true;
        assert!(project.split_clip(id, 9.0).is_err());
    }

    #[test]
    fn rejects_invalid_documents_and_recovers_prior_save() {
        let dir = temp_directory();
        let path = dir.join("session.noctave");
        let mut project = Project::new();
        project.save(&path).unwrap();
        project.name = "Second save".into();
        project.save(&path).unwrap();
        fs::write(&path, "interrupted").unwrap();
        let (recovered, source) = Project::load_with_recovery(&path).unwrap();
        assert_eq!(source, Project::backup_path(&path));
        assert_eq!(recovered.name, "Untitled session");
        project.bpm = f64::NAN;
        assert!(project.save(&path).is_err());
        project.bpm = 120.0;
        project.time_signature = [4, 3];
        assert!(project.validate().is_err());
        fs::write(&path, r#"{"version":999}"#).unwrap();
        assert!(Project::load(&path).unwrap_err().contains("999"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn newer_autosave_is_available_without_overwriting_a_valid_save() {
        let dir = temp_directory();
        let path = dir.join("session.noctave.json");
        let recovery_path = Project::recovery_path(&path);
        let mut project = Project::new();
        project.save(&path).unwrap();
        project.name = "Unsaved edits".into();
        project.save_recovery(&path).unwrap();

        let now = std::time::SystemTime::now();
        let set_modified = |file: &Path, timestamp| {
            fs::OpenOptions::new().write(true).open(file).unwrap()
                .set_modified(timestamp).unwrap();
        };
        set_modified(&path, now - std::time::Duration::from_secs(20));
        set_modified(&recovery_path, now - std::time::Duration::from_secs(10));
        assert_eq!(Project::newer_recovery(&path).unwrap().name, "Unsaved edits");
        assert_eq!(Project::load(&path).unwrap().name, "Untitled session");

        set_modified(&path, now);
        assert!(Project::newer_recovery(&path).is_none());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn import_copies_wav_without_changing_original_and_reads_pcm() {
        let dir = temp_directory();
        let source = dir.join("source.wav");
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 8000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(&source, spec).unwrap();
        for _ in 0..8000 {
            writer.write_sample(16384_i16).unwrap();
        }
        writer.finalize().unwrap();
        let original = fs::read(&source).unwrap();
        let mut project = Project::new();
        let track = project.add_track(TrackKind::Audio);
        let id = project.import_wav(&source, track, 0.0, &dir).unwrap();
        let clip = project.find_clip(id).unwrap();
        assert_eq!(clip.length_beats, 2.0);
        let ClipContent::Audio { path, .. } = &clip.content else {
            panic!()
        };
        assert_eq!(
            fs::read(Project::resolve_audio_path(path, &dir)).unwrap(),
            original
        );
        assert_eq!(fs::read(&source).unwrap(), original);
        assert_eq!(load_wave(&source).unwrap().samples[0], [0.5, 0.5]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn save_as_consolidates_relative_assets_and_preserves_sources() {
        let original_dir = temp_directory();
        let destination_dir = temp_directory();
        let source = original_dir.join("capture.wav");
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 48000,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        };
        let mut writer = hound::WavWriter::create(&source, spec).unwrap();
        for _ in 0..480 {
            writer.write_sample(0.25_f32).unwrap();
            writer.write_sample(-0.25_f32).unwrap();
        }
        writer.finalize().unwrap();
        let mut project = Project::new();
        let track = project.add_track(TrackKind::Audio);
        project
            .import_wav(&source, track, 0.0, &original_dir)
            .unwrap();
        let saved = project
            .save_as(destination_dir.join("portable.noctave"), &original_dir)
            .unwrap();
        let ClipContent::Audio { path, .. } = &saved.tracks[0].clips[0].content else {
            panic!()
        };
        let copied = Project::resolve_audio_path(path, &destination_dir);
        assert!(copied.is_file());
        assert_eq!(fs::read(copied).unwrap(), fs::read(&source).unwrap());
        fs::remove_dir_all(original_dir).unwrap();
        assert_eq!(
            load_wave(Project::resolve_audio_path(path, &destination_dir))
                .unwrap()
                .samples
                .len(),
            480
        );
        fs::remove_dir_all(destination_dir).unwrap();
    }

    #[test]
    fn tempo_edit_preserves_audio_seconds_and_midi_beats() {
        let mut project = Project::new();
        let audio = project.add_track(TrackKind::Audio);
        let midi = project.add_track(TrackKind::Midi);
        project.find_track_mut(audio).unwrap().clips.push(Clip {
            id: Uuid::new_v4(),
            name: "Capture".into(),
            start_beat: 8.0,
            length_beats: 4.0,
            source_offset_beats: 2.0,
            locked: false,
            source_clip: None,
            audio_edit: Default::default(),
            warp_source: None,
            midi_controls: Vec::new(),
            content: ClipContent::Audio {
                path: "source.wav".into(),
                peaks: Vec::new(),
                source_duration_seconds: 4.0,
            },
        });
        project.find_track_mut(midi).unwrap().clips.push(Clip::midi(
            "Keys",
            8.0,
            4.0,
            vec![note()],
        ));
        project.set_bpm(60.0).unwrap();
        assert_eq!(project.find_track(audio).unwrap().clips[0].start_beat, 8.0);
        assert_eq!(
            project.find_track(audio).unwrap().clips[0].length_beats,
            2.0
        );
        assert_eq!(
            project.find_track(audio).unwrap().clips[0].source_offset_beats,
            1.0
        );
        assert_eq!(project.find_track(midi).unwrap().clips[0].length_beats, 4.0);
        assert!(project.set_bpm(f64::INFINITY).is_err());
    }

    #[test]
    fn tempo_automation_preserves_audio_and_source_seconds_across_edits() {
        let mut project = Project::new();
        let audio = project.add_track(TrackKind::Audio);
        let midi = project.add_track(TrackKind::Midi);
        let clip = Clip {
            id: Uuid::new_v4(),
            name: "Capture".into(),
            start_beat: 4.0,
            length_beats: 8.0,
            source_offset_beats: 2.0,
            locked: false,
            source_clip: None,
            audio_edit: Default::default(),
            warp_source: None,
            midi_controls: Vec::new(),
            content: ClipContent::Audio {
                path: "source.wav".into(),
                peaks: vec![0.2],
                source_duration_seconds: 8.0,
            },
        };
        let audio_id = clip.id;
        project.find_track_mut(audio).unwrap().clips.push(clip);
        project.find_track_mut(midi).unwrap().clips.push(Clip::midi(
            "Keys",
            4.0,
            8.0,
            vec![note()],
        ));
        project
            .set_tempo_map(vec![
                TempoPoint::new(16.0, 180.0, TempoCurve::Step),
                TempoPoint::new(0.0, 60.0, TempoCurve::Linear),
            ])
            .unwrap();
        let clip = project.find_clip(audio_id).unwrap();
        assert!((project.seconds_between(clip.start_beat, clip.end_beat()) - 4.0).abs() < 1e-9);
        assert_eq!(clip.source_offset_beats, 2.0);
        assert_eq!(project.find_track(midi).unwrap().clips[0].length_beats, 8.0);
        project.set_bpm(90.0).unwrap();
        let clip = project.find_clip(audio_id).unwrap();
        assert!((project.seconds_between(clip.start_beat, clip.end_beat()) - 4.0).abs() < 1e-9);
        assert_eq!(clip.source_offset_beats * 60.0 / project.bpm, 1.0);
        project.set_tempo_map(Vec::new()).unwrap();
        let clip = project.find_clip(audio_id).unwrap();
        assert!((clip.length_beats - 6.0).abs() < 1e-9);
    }

    #[test]
    fn tempo_automation_split_trim_and_move_keep_the_same_source_samples() {
        let mut project = Project::new();
        project
            .set_tempo_map(vec![
                TempoPoint::new(0.0, 60.0, TempoCurve::Linear),
                TempoPoint::new(8.0, 180.0, TempoCurve::Step),
            ])
            .unwrap();
        let track = project.add_track(TrackKind::Audio);
        let clip = Clip {
            id: Uuid::new_v4(),
            name: "Capture".into(),
            start_beat: 0.0,
            length_beats: 8.0,
            source_offset_beats: 0.0,
            locked: false,
            source_clip: None,
            audio_edit: Default::default(),
            warp_source: None,
            midi_controls: Vec::new(),
            content: ClipContent::Audio {
                path: "source.wav".into(),
                peaks: vec![0.2],
                source_duration_seconds: 8.0,
            },
        };
        let id = clip.id;
        project.find_track_mut(track).unwrap().clips.push(clip);
        let right = project.split_clip(id, 4.0).unwrap();
        let expected_offset_seconds = project.seconds_at_beat(4.0);
        assert!(
            (project.find_clip(right).unwrap().source_offset_beats * 60.0 / project.bpm
                - expected_offset_seconds)
                .abs()
                < 1e-9
        );
        project.trim_clip(right, 5.0, 2.0).unwrap();
        let offset_seconds = project.seconds_at_beat(5.0);
        assert!(
            (project.find_clip(right).unwrap().source_offset_beats * 60.0 / project.bpm
                - offset_seconds)
                .abs()
                < 1e-9
        );
        let length_seconds = project.seconds_between(5.0, 7.0);
        project.move_clip(right, track, 10.0).unwrap();
        let clip = project.find_clip(right).unwrap();
        assert!(
            (project.seconds_between(clip.start_beat, clip.end_beat()) - length_seconds).abs()
                < 1e-9
        );
        assert!((clip.source_offset_beats * 60.0 / project.bpm - offset_seconds).abs() < 1e-9);
    }

    #[test]
    fn tempo_map_is_backward_compatible_and_survives_save_load() {
        let old: Project =
            serde_json::from_str(r#"{"name":"Legacy","bpm":96,"time_signature":[7,8]}"#).unwrap();
        assert!(old.tempo_map.is_empty());
        assert_eq!(old.seconds_at_beat(7.0), 7.0 * 60.0 / 96.0);
        let mut project = old;
        let point = TempoPoint::new(7.0, 140.0, TempoCurve::Linear);
        project
            .set_tempo_map(vec![
                point.clone(),
                TempoPoint::new(14.0, 180.0, TempoCurve::Step),
            ])
            .unwrap();
        let dir = temp_directory();
        let path = dir.join("tempo.noctave");
        project.save(&path).unwrap();
        let loaded = Project::load(&path).unwrap();
        assert_eq!(loaded.tempo_map, project.tempo_map);
        assert_eq!(loaded.tempo_map[0].id, point.id);
        assert_eq!(loaded.beats_per_bar(), 3.5);
        assert_eq!(loaded.seconds_at_beat(20.0), project.seconds_at_beat(20.0));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn invalid_tempo_map_edit_is_atomic_and_upsert_retains_identity() {
        let mut project = Project::new();
        let point = TempoPoint::new(4.0, 100.0, TempoCurve::Step);
        project.set_tempo_map(vec![point.clone()]).unwrap();
        let snapshot = serde_json::to_string(&project).unwrap();
        assert!(
            project
                .set_tempo_map(vec![
                    point.clone(),
                    TempoPoint::new(4.0, 80.0, TempoCurve::Step)
                ])
                .is_err()
        );
        assert_eq!(serde_json::to_string(&project).unwrap(), snapshot);
        project
            .upsert_tempo_point(TempoPoint::new(4.0, 80.0, TempoCurve::Linear))
            .unwrap();
        assert_eq!(project.tempo_map.len(), 1);
        assert_eq!(project.tempo_map[0].id, point.id);
        assert_eq!(project.tempo_map[0].bpm, 80.0);
        project.tempo_map[0].beat = f64::NAN;
        assert!(project.validate().is_err());
    }

    #[test]
    fn tempo_render_signature_invalidates_curves_but_preserves_legacy_and_point_ids() {
        let mut project = Project::new();
        let track = project.add_track(TrackKind::Midi);
        let legacy = render_signature(
            project.find_track(track).unwrap(),
            project.bpm,
            project.time_signature,
        );
        assert_eq!(
            project.render_signature(project.find_track(track).unwrap()),
            legacy
        );
        project
            .set_tempo_map(vec![
                TempoPoint::new(0.0, 80.0, TempoCurve::Linear),
                TempoPoint::new(8.0, 120.0, TempoCurve::Step),
            ])
            .unwrap();
        let signature = project.render_signature(project.find_track(track).unwrap());
        assert_ne!(signature, legacy);
        project.tempo_map[0].id = Uuid::new_v4();
        assert_eq!(
            project.render_signature(project.find_track(track).unwrap()),
            signature
        );
        project.tempo_map[0].curve = TempoCurve::Step;
        assert_ne!(
            project.render_signature(project.find_track(track).unwrap()),
            signature
        );
    }

    #[test]
    fn split_and_trim_waveform_keeps_original_source_extent() {
        let mut project = Project::new();
        let track = project.add_track(TrackKind::Audio);
        let clip = Clip {
            id: Uuid::new_v4(),
            name: "Recorded".into(),
            start_beat: 0.0,
            length_beats: 8.0,
            source_offset_beats: 0.0,
            locked: false,
            source_clip: None,
            audio_edit: Default::default(),
            warp_source: None,
            midi_controls: Vec::new(),
            content: ClipContent::Audio {
                path: "source.wav".into(),
                peaks: vec![0.1, 0.8],
                source_duration_seconds: 4.0,
            },
        };
        let id = clip.id;
        project.find_track_mut(track).unwrap().clips.push(clip);
        let right = project.split_clip(id, 4.0).unwrap();
        project.trim_clip(right, 5.0, 1.0).unwrap();
        assert_eq!(
            project
                .find_clip(right)
                .unwrap()
                .audio_source_length_beats(120.0),
            Some(8.0)
        );
        assert_eq!(project.find_clip(right).unwrap().source_offset_beats, 5.0);
        project.set_bpm(60.0).unwrap();
        assert_eq!(
            project
                .find_clip(right)
                .unwrap()
                .audio_source_length_beats(60.0),
            Some(4.0)
        );
        assert_eq!(project.find_clip(right).unwrap().source_offset_beats, 2.5);
    }

    #[test]
    fn render_signature_keeps_mix_controls_live_and_invalidates_note_edits() {
        let mut track = Track::new(TrackKind::Midi);
        track.clips.push(Clip::midi("Keys", 0.0, 4.0, vec![note()]));
        let signature = render_signature(&track, 120.0, [4, 4]);
        track.gain = 0.5;
        track.pan = -1.0;
        track.muted = true;
        track.armed = true;
        track.render_cache = Some(TrackRenderCache {
            path: "render.wav".into(),
            signature: signature.clone(),
            length_beats: 4.0,
            storage: crate::cache::CacheStorage::Persistent,
        });
        assert_eq!(render_signature(&track, 120.0, [4, 4]), signature);
        let ClipContent::Midi { notes } = &mut track.clips[0].content else {
            panic!()
        };
        notes[0].pitch = 67;
        assert_ne!(render_signature(&track, 120.0, [4, 4]), signature);
        assert_ne!(
            render_signature(&track, 90.0, [4, 4]),
            render_signature(&track, 120.0, [4, 4])
        );
    }

    #[test]
    fn save_as_copies_valid_render_cache_and_retains_original_midi() {
        let original_dir = temp_directory();
        let destination_dir = temp_directory();
        let cache_path = original_dir.join("render.wav");
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 8000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(&cache_path, spec).unwrap();
        for _ in 0..8000 {
            writer.write_sample(1000_i16).unwrap();
        }
        writer.finalize().unwrap();
        let mut project = Project::new();
        let id = project.add_track(TrackKind::Midi);
        let track = project.find_track_mut(id).unwrap();
        track.clips.push(Clip::midi("Keys", 0.0, 4.0, vec![note()]));
        track.render_cache = Some(TrackRenderCache {
            path: "render.wav".into(),
            signature: render_signature(track, 120.0, [4, 4]),
            length_beats: 4.0,
            storage: crate::cache::CacheStorage::Persistent,
        });
        let saved = project
            .save_as(destination_dir.join("session.json"), &original_dir)
            .unwrap();
        let track = saved.find_track(id).unwrap();
        let cache = track.render_cache.as_ref().unwrap();
        assert!(Project::resolve_audio_path(&cache.path, &destination_dir).is_file());
        assert_eq!(cache.signature, render_signature(track, 120.0, [4, 4]));
        assert!(matches!(track.clips[0].content, ClipContent::Midi { .. }));
        fs::remove_dir_all(original_dir).unwrap();
        assert_eq!(
            load_wave(Project::resolve_audio_path(&cache.path, &destination_dir))
                .unwrap()
                .samples
                .len(),
            8000
        );
        fs::remove_dir_all(destination_dir).unwrap();
    }

    #[test]
    fn section_slices_preserve_sustain_and_have_independent_stable_ids() {
        let mut project = Project::new();
        let section = SongSection::new("Verse", 0.0, 1.0);
        let id = section.id;
        project.sections.push(section);
        let mut ids = std::collections::HashSet::from([id]);
        for _ in 0..2 {
            let track_id = project.add_track(TrackKind::Midi);
            let track = project.find_track_mut(track_id).unwrap();
            track.native_instrument = Some(crate::synth::NativeInstrument::Synth(Default::default()));
            let mut sustained = note();
            sustained.start_beat = 0.0;
            sustained.length_beats = 3.0;
            track.clips.push(Clip::midi("Phrase", 0.0, 4.0, vec![sustained]));
            let slice = project.slice_project_for_region(track_id, RegionCacheKind::Section, id, 0.0, 1.0).unwrap();
            slice.validate().unwrap();
            let clip = &slice.tracks[0].clips[0];
            assert!(ids.insert(clip.id));
            assert_eq!(clip.effective_notes()[0].length_beats, 3.0);
            assert_eq!(Project::section_midi_clip(project.find_track(track_id).unwrap(), id, 0.0, 1.0).unwrap().id, clip.id);
        }
    }

    #[test]
    fn region_signatures_and_save_as_preserve_untouched_clips_and_sections() {
        let original_dir = temp_directory();
        let destination_dir = temp_directory();
        let wav_path = original_dir.join("clip1.wav");
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 8000,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        };
        let mut writer = hound::WavWriter::create(&wav_path, spec).unwrap();
        for _ in 0..8000 {
            writer.write_sample(0.1_f32).unwrap();
            writer.write_sample(0.1_f32).unwrap();
        }
        writer.finalize().unwrap();

        let mut project = Project::new();
        let s1 = SongSection::new("Verse", 0.0, 4.0);
        let s2 = SongSection::new("Chorus", 4.0, 4.0);
        let sec1 = s1.id;
        let sec2 = s2.id;
        project.sections.push(s1);
        project.sections.push(s2);
        let tid = project.add_track(TrackKind::Midi);
        let clip1 = Clip::midi("Clip 1", 0.0, 4.0, vec![note()]);
        let clip2 = Clip::midi("Clip 2", 4.0, 4.0, vec![note()]);
        let c1_id = clip1.id;
        let c2_id = clip2.id;
        {
            let tr = project.find_track_mut(tid).unwrap();
            tr.native_instrument = Some(crate::synth::NativeInstrument::Synth(Default::default()));
            tr.clips.push(clip1);
            tr.clips.push(clip2);
        }
        let s_c1_before = project.region_render_signature(
            project.find_track(tid).unwrap(),
            RegionCacheKind::Clip,
            c1_id,
            0.0,
            4.0,
        );
        let s_c2_before = project.region_render_signature(
            project.find_track(tid).unwrap(),
            RegionCacheKind::Clip,
            c2_id,
            4.0,
            8.0,
        );
        let s_v_before = project.region_render_signature(
            project.find_track(tid).unwrap(),
            RegionCacheKind::Section,
            sec1,
            0.0,
            4.0,
        );
        let s_ch_before = project.region_render_signature(
            project.find_track(tid).unwrap(),
            RegionCacheKind::Section,
            sec2,
            4.0,
            8.0,
        );
        project.find_track_mut(tid).unwrap().region_caches.push(
            RegionRenderCache {
                id: Uuid::new_v4(),
                kind: RegionCacheKind::Clip,
                region_id: c1_id,
                path: "clip1.wav".into(),
                signature: s_c1_before.clone(),
                start_beat: 0.0,
                end_beat: 4.0,
                render_end_beat: 4.5,
                storage: crate::cache::CacheStorage::Persistent,
            },
        );
        assert!(project.clip_is_frozen(
            project.find_track(tid).unwrap(),
            &project.find_track(tid).unwrap().clips[0]
        ));
        assert!(!project.clip_is_frozen(
            project.find_track(tid).unwrap(),
            &project.find_track(tid).unwrap().clips[1]
        ));

        // Mutate Clip 2 only -> Clip 1 & Verse remain valid; Clip 2 & Chorus invalidate
        if let ClipContent::Midi { notes } = &mut project.find_track_mut(tid).unwrap().clips[1].content {
            notes[0].pitch = 72;
        }
        let tr = project.find_track(tid).unwrap();
        assert_eq!(
            project.region_render_signature(tr, RegionCacheKind::Clip, c1_id, 0.0, 4.0),
            s_c1_before
        );
        assert_ne!(
            project.region_render_signature(tr, RegionCacheKind::Clip, c2_id, 4.0, 8.0),
            s_c2_before
        );
        assert_eq!(
            project.region_render_signature(tr, RegionCacheKind::Section, sec1, 0.0, 4.0),
            s_v_before
        );
        assert_ne!(
            project.region_render_signature(tr, RegionCacheKind::Section, sec2, 4.0, 8.0),
            s_ch_before
        );
        assert_eq!(project.valid_region_caches(tr).len(), 1);

        let saved = project
            .save_as(destination_dir.join("session.noctave"), &original_dir)
            .unwrap();
        let saved_tr = saved.find_track(tid).unwrap();
        assert_eq!(saved_tr.region_caches.len(), 1);
        assert!(
            Project::resolve_audio_path(&saved_tr.region_caches[0].path, &destination_dir).is_file()
        );
        fs::remove_dir_all(original_dir).unwrap();
        fs::remove_dir_all(destination_dir).unwrap();
    }
}
