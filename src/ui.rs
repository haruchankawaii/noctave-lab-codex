use crate::accompaniment::AccompanimentPreview;
use crate::audio::{
    AudioBackend, AudioRecordingPreview, AudioSettings, InputProcessingSettings,
};
use crate::auto_mix::AutoMixPreview;
use crate::bass::BassPreview;
use crate::chord_map::{ChordFamily, ChordFunction, ChordId, GraphOptions, MapStyle};
use crate::drums::DrumSettings;
use crate::export::{ExportFormat, RenderQuality};
use crate::external_drum_rack::PadPreset;
use crate::harmony::{HarmonyGenre, HarmonyMood, HarmonyPreview};
use crate::ideas::IdeaPreviewMode;
use crate::instrument_controls::HostReleaseSettings;
use crate::master_assistant::MasterPreview;
use crate::mix_assistant::MixReport;
use crate::model::{
    AudioInputSource, ClipContent, Note, PluginRef, Project, Track, TrackKind,
};
use crate::performance::PerformanceSnapshot;
use crate::rhythm::{DrumClass, RhythmPreview};
use crate::routing::{EffectTarget, MixerNode};
use crate::song::SectionVariation;
use crate::synth::SynthSettings;
use crate::tuner::{TunerReading, TunerSettings};
use crate::windows_audio::WindowsStreamDiagnostics;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiPlugin {
    pub path: String,
    pub class_id: String,
    pub name: String,
    pub vendor: String,
    pub is_effect: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UiParameter {
    pub id: u32,
    pub name: String,
    pub value: f64,
    pub default_value: f64,
    pub step_count: i32,
    pub read_only: bool,
    pub can_automate: bool,
    pub pending: bool,
    pub display: String,
    pub unit: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UiAnalysis {
    pub track: Uuid,
    pub notes: Vec<Note>,
    pub confidence: f32,
    pub warnings: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UiIdeaPreview {
    pub source: Uuid,
    pub mode: IdeaPreviewMode,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UiMidiTake {
    pub track: Uuid,
    pub start_beat: f64,
    pub length_beats: f64,
    pub notes: Vec<Note>,
    pub held_notes: Vec<u8>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UiCacheStatus {
    pub status: String,
    pub used_bytes: u64,
    pub file_count: usize,
    pub states: Vec<(Uuid, String)>,
    pub region_summaries: HashMap<Uuid, String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UiSeparationStatus {
    #[default]
    Idle,
    Preparing,
    Running,
    Cancelling,
    Completed,
    Cancelled,
    Failed,
}

impl UiSeparationStatus {
    pub fn busy(self) -> bool {
        matches!(self, Self::Preparing | Self::Running | Self::Cancelling)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct UiSeparationState {
    pub status: UiSeparationStatus,
    pub progress: Option<f32>,
    pub phase: String,
    pub message: String,
    pub chosen_file_name: Option<String>,
    pub source_name: Option<String>,
    pub source_clip: Option<Uuid>,
    pub result_labels: Vec<String>,
    pub result_pan_labels: Vec<String>,
    pub can_resume: bool,
    pub applied: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UiTranscriptionStatus {
    #[default]
    Idle,
    Preparing,
    Running,
    Cancelling,
    Completed,
    Cancelled,
    Failed,
}

impl UiTranscriptionStatus {
    pub fn busy(self) -> bool {
        matches!(self, Self::Preparing | Self::Running | Self::Cancelling)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct UiTranscriptionState {
    pub status: UiTranscriptionStatus,
    pub progress: Option<f32>,
    pub phase: String,
    pub message: String,
    pub chosen_file_name: Option<String>,
    pub source_name: Option<String>,
    pub note_count: usize,
    pub pitch_range: Option<(u8, u8)>,
    pub warnings: Vec<String>,
    pub can_resume: bool,
    pub applied: bool,
}

#[derive(Clone, Debug)]
pub struct AudioView {
    pub tuner_settings: TunerSettings,
    pub tuner_reading: Option<TunerReading>,
    pub cache_status: UiCacheStatus,
    pub audio_error: Option<String>,
    pub active_engine: bool,
    pub chord_map_preview_index: Option<usize>,
    pub performance: PerformanceSnapshot,
    pub playback_start: f64,
    pub playing: bool,
    pub recording: bool,
    pub count_in_beats_remaining: f64,
    pub metronome: bool,
    pub position_beats: f64,
    pub peak_left: f32,
    pub peak_right: f32,
    pub channel_peaks: HashMap<Uuid, [f32; 2]>,
    pub input_peak: f32,
    pub input_raw_peak: f32,
    pub input_peak_channels: [f32; 2],
    pub input_channels: u32,
    pub input_channel_available: bool,
    pub monitor_buffer_frames: u32,
    pub monitor_rebuffers: u64,
    pub backend: AudioBackend,
    pub device_backend: AudioBackend,
    pub raw_input: bool,
    pub low_latency: bool,
    pub input_pair: [u16; 2],
    pub output_pair: [u16; 2],
    pub input_channel_names: Vec<String>,
    pub output_channel_names: Vec<String>,
    pub available_sample_rates: Vec<u32>,
    pub capture_diagnostics: Option<WindowsStreamDiagnostics>,
    pub playback_diagnostics: Option<WindowsStreamDiagnostics>,
    pub direct_monitor: bool,
    pub monitoring_active: bool,
    pub wet_monitoring: bool,
    pub monitor_effect_latency_frames: u32,
    pub recording_offset_ms: f64,
    pub playback_buffer_periods: u32,
    pub external_drum_pending: bool,
    pub auto_low_latency_recording: bool,
    pub low_latency_recording_active: bool,
    pub low_latency_bypassed_effects: Vec<crate::recording_mode::EffectTarget>,
    pub input_processing: InputProcessingSettings,
    pub estimated_monitor_latency_ms: f64,
    pub input_buffer_frames: u32,
    pub output_queue_frames: u32,
    pub output_target_frames: u32,
    pub input_drops: u64,
    pub audio_take: Option<AudioRecordingPreview>,
    pub audio_takes: Vec<AudioRecordingPreview>,
    pub sample_rate: u32,
    pub buffer_size: u32,
    pub actual_buffer_size: u32,
    pub input_device: String,
    pub output_device: String,
    pub input_devices: Vec<String>,
    pub output_devices: Vec<String>,
    pub underruns: u64,
    pub plugins: std::sync::Arc<[UiPlugin]>,
    pub parameters: Vec<UiParameter>,
    pub instrument_outputs: Vec<crate::plugins::InstrumentOutputPort>,
    pub effect_parameters: Vec<UiParameter>,
    pub effect_parameter_target: Option<EffectTarget>,
    pub effect_editor_open: bool,
    pub effect_sidechain_supported: bool,
    pub message: String,
    pub midi_inputs: Vec<String>,
    pub midi_selected: Option<usize>,
    pub midi_drops: u64,
    pub midi_take: Option<UiMidiTake>,
    pub midi_takes: Vec<UiMidiTake>,
    pub live_notes: Vec<(Uuid, u8)>,
    pub analysis: Option<UiAnalysis>,
    pub analysis_pending: bool,
    pub separation: UiSeparationState,
    pub transcription: UiTranscriptionState,
    pub export_pending: bool,
    pub idea_preview: Option<UiIdeaPreview>,
    pub loopback_running: bool,
    pub loopback_result: Option<Result<crate::recording_timing::LoopbackMeasurement, String>>,
}

impl Default for AudioView {
    fn default() -> Self {
        let settings = AudioSettings::default();
        Self {
            tuner_settings: TunerSettings::default(),
            tuner_reading: None,
            cache_status: UiCacheStatus::default(),
            audio_error: None,
            active_engine: false,
            chord_map_preview_index: None,
            performance: PerformanceSnapshot::default(),
            playback_start: 0.0,
            playing: false,
            recording: false,
            count_in_beats_remaining: 0.0,
            metronome: false,
            position_beats: 0.0,
            peak_left: 0.0,
            peak_right: 0.0,
            channel_peaks: HashMap::new(),
            input_peak: 0.0,
            input_raw_peak: 0.0,
            input_peak_channels: [0.0; 2],
            input_channels: 0,
            input_channel_available: false,
            monitor_buffer_frames: 0,
            monitor_rebuffers: 0,
            backend: settings.backend,
            device_backend: settings.backend,
            raw_input: settings.raw_input,
            low_latency: settings.low_latency,
            input_pair: settings.input_pair,
            output_pair: settings.output_pair,
            input_channel_names: Vec::new(),
            output_channel_names: Vec::new(),
            available_sample_rates: Vec::new(),
            capture_diagnostics: None,
            playback_diagnostics: None,
            direct_monitor: false,
            monitoring_active: false,
            wet_monitoring: false,
            monitor_effect_latency_frames: 0,
            recording_offset_ms: settings.recording_offset_ms,
            playback_buffer_periods: settings.playback_buffer_periods,
            external_drum_pending: false,
            auto_low_latency_recording: settings.auto_low_latency_recording,
            low_latency_recording_active: false,
            low_latency_bypassed_effects: Vec::new(),
            input_processing: settings.input_processing,
            estimated_monitor_latency_ms: 0.0,
            input_buffer_frames: 0,
            output_queue_frames: 0,
            output_target_frames: 0,
            input_drops: 0,
            audio_take: None,
            audio_takes: Vec::new(),
            sample_rate: settings.sample_rate,
            buffer_size: settings.buffer_size,
            actual_buffer_size: settings.buffer_size,
            input_device: String::new(),
            output_device: String::new(),
            input_devices: Vec::new(),
            output_devices: Vec::new(),
            underruns: 0,
            plugins: Default::default(),
            parameters: Vec::new(),
            instrument_outputs: Vec::new(),
            effect_parameters: Vec::new(),
            effect_parameter_target: None,
            effect_editor_open: false,
            effect_sidechain_supported: false,
            message: String::new(),
            midi_inputs: Vec::new(),
            midi_selected: None,
            midi_drops: 0,
            midi_take: None,
            midi_takes: Vec::new(),
            live_notes: Vec::new(),
            analysis: None,
            analysis_pending: false,
            separation: UiSeparationState::default(),
            transcription: UiTranscriptionState::default(),
            export_pending: false,
            idea_preview: None,
            loopback_running: false,
            loopback_result: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub enum UiAction {
    PreviewLibrary(Box<crate::audition::Sound>),
    Play,
    Pause,
    Stop,
    Seek(f64),
    SetPlaybackStart(f64),
    StartRecording { track: Uuid },
    AddGuitarDiTrack { input: AudioInputSource },
    StopRecording,
    ProjectChanged,
    Save,
    SaveAs,
    New,
    Open,
    ImportAudio,
    ImportAudioAt { track: Uuid, beat: f64 },
    ChooseSeparationAudio,
    StartSeparation {
        source_clip: Option<Uuid>,
        labels: Vec<String>,
        stereo_positions: bool,
    },
    CancelSeparation,
    ResumeSeparation,
    ImportSeparationResults,
    ApplySeparationResults { mute_source: bool },
    ChooseTranscriptionAudio,
    StartTranscription {
        source_clip: Option<Uuid>,
        role: String,
    },
    CancelTranscription,
    ResumeTranscription,
    ApplyTranscription,
    ImportMidi,
    ImportMidiAt { track: Option<Uuid>, beat: f64 },
    ExportMidi,
    ExportWav,
    ExportFlac,
    ExportSelection {
        selection: crate::export::ExportSelection,
        format: ExportFormat,
    },
    ExportStems,
    ExportGeneratedParts,
    CancelExport,
    ScanPlugins,
    ScanPluginFolder,
    LoadPlugin { track: Uuid, plugin: PluginRef },
    AddInstrumentTrack { plugin: PluginRef },
    AddIdeaPreviewInstrument { idea: Uuid, plugin: PluginRef },
    LoadNativeSynth {
        track: Option<Uuid>,
        settings: SynthSettings,
    },
    LoadNativeDrums {
        track: Option<Uuid>,
        settings: Box<DrumSettings>,
    },
    AuditionDrum {
        track: Uuid,
        note: u8,
        velocity: f32,
    },
    ImportDrumPreset { track: Uuid },
    ExportDrumPreset { track: Uuid },
    ImportSynthPreset { track: Uuid },
    ExportSynthPreset { track: Uuid },
    SaveSignatureTone { track: Uuid },
    RecallSignatureTone { track: Uuid },
    GuitarTones(GuitarToneAction),
    ApplyMetalcoreTone { track: Uuid },
    UnloadPlugin { track: Uuid },
    SetParameter { track: Uuid, id: u32, value: f64 },
    RouteInstrumentOutput {
        source: crate::routing::InstrumentOutput,
        bus: Option<Uuid>,
        name: Option<String>,
    },
    SetHostRelease {
        track: Uuid,
        settings: HostReleaseSettings,
    },
    LoadEffectPlugin {
        target: MixerNode,
        plugin: PluginRef,
        index: usize,
    },
    OpenEffectEditor { target: MixerNode, effect: Uuid },
    AutomateVstParameter { target: crate::routing::EffectTarget, parameter: u32, beat: f64 },
    SetEffectParameter {
        target: MixerNode,
        effect: Uuid,
        id: u32,
        value: f64,
    },
    CreateExternalDrumRack { track: Uuid },
    AddExternalDrumPad { rack: Uuid, note: u8 },
    RebuildExternalDrumRack { rack: Uuid },
    ApplyExternalDrumPreset { rack: Uuid, preset: PadPreset },
    AuditionExternalDrumPad {
        rack: Uuid,
        note: u8,
        velocity: f32,
    },
    OpenPluginEditor { track: Uuid },
    Metronome(bool),
    BrowseAudioBackend(AudioBackend),
    OpenAudioControlPanel,
    ConfigureAudio {
        backend: AudioBackend,
        raw_input: bool,
        low_latency: bool,
        input_pair: [u16; 2],
        output_pair: [u16; 2],
        input_device: Option<String>,
        output_device: Option<String>,
        sample_rate: u32,
        buffer_size: u32,
        playback_buffer_periods: u32,
    },
    SetInputProcessing(InputProcessingSettings),
    SetAutoLowLatencyRecording(bool),
    SetRecordingOffset(f64),
    PreviewChordMap { chords: Vec<Vec<u8>> },
    StopChordMap,
    SetTunerSettings(TunerSettings),
    SetTrackInput {
        track: Uuid,
        source: AudioInputSource,
    },
    AuditionNote { track: Uuid, note: u8, velocity: f32 },
    NoteOn {
        track: Uuid,
        note: u8,
        velocity: f32,
    },
    NoteOff { track: Uuid, note: u8 },
    Panic,
    ConnectMidi { index: Option<usize> },
    AnalyzeIdea { track: Uuid },
    AnalyzeIdeaStack,
    GenerateHarmony,
    AnalyzeRhythm,
    CalibrateDrums { class: DrumClass },
    GenerateRhythm,
    PreviewRhythm { candidate: usize },
    ApplyRhythm { candidate: usize },
    CancelRhythm,
    StopRhythmPreview,
    ResetDrumCalibration,
    ResetRhythmEdits,
    GenerateAutoMix,
    CancelAutoMix,
    PreviewAutoMix { candidate: Option<usize> },
    StopAutoMixPreview,
    ApplyAutoMix { candidate: usize },
    LoadReferenceTrack { for_master: bool },
    AnalyzeClipAsReference { clip: Uuid, for_master: bool },
    ClearReferenceTrack { for_master: bool },
    CompareReference { for_master: bool },
    StopReferenceComparison,
    DetectTempo { clip: Uuid },
    PreviewDetectedTempo,
    StopTempoPreview,
    ApplyDetectedTempo,
    CloseTempoDetector,
    FitAudioTempo { clip: Uuid, target_beats: f64, markers: Vec<crate::audio_warp::WarpMarker> },
    SnapWarpMarker { clip: Uuid, marker: usize },
    CancelAudioTempoFit,
    BounceAudioClip { clip: Uuid },
    AnalyzeMaster,
    GenerateAutoMaster,
    CancelMaster,
    PreviewMaster {
        candidate: Option<usize>,
        selected: Vec<usize>,
    },
    StopMasterPreview,
    ApplyMaster {
        candidate: usize,
        selected: Vec<usize>,
    },
    ApplyAutoMaster { candidate: usize },
    ResetMaster,
    AnalyzeMix,
    CancelMix,
    PreviewMix { processed: bool },
    StopMixPreview,
    ApplyMix { selected: Vec<usize> },
    ResetMix,
    GenerateBass,
    GenerateAccompaniment {
        section: Option<Uuid>,
        include_counterpoint: bool,
    },
    CancelAccompaniment,
    PreviewAccompaniment,
    ApplyAccompaniment,
    CancelBass,
    PreviewBass { candidate: usize },
    ApplyBass { candidate: usize },
    StopBassPreview,
    DuplicateSection {
        section: Uuid,
        start_beat: f64,
        variation: SectionVariation,
    },
    CleanCache,
    RetryAutoFreeze { track: Uuid },
    CancelHarmony,
    PreviewHarmony { candidate: usize },
    ApplyHarmony { candidate: usize },
    StopHarmonyPreview,
    ReinterpretIdea { source: Uuid },
    PreviewIdea {
        source: Uuid,
        mode: IdeaPreviewMode,
        target: Option<Uuid>,
    },
    StopIdeaPreview,
    CancelAnalysis,
    ApplyIdeaInterpretation { track: Uuid },
    FreezeTrack { track: Uuid },
    UnfreezeTrack { track: Uuid },
    FreezeRegion {
        track: Uuid,
        kind: crate::model::RegionCacheKind,
        region_id: Uuid,
        start_beat: f64,
        end_beat: f64,
    },
    UnfreezeRegion {
        track: Uuid,
        region_id: Uuid,
    },
    RunLoopbackTest,
    CancelLoopbackTest,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[derive(serde::Deserialize)]
#[derive(serde::Serialize)]
#[serde(deny_unknown_fields)]
pub enum WorkspaceTab {
    #[default]
    Arrange,
    Ideas,
    Mixing,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[derive(serde::Deserialize)]
#[derive(serde::Serialize)]
#[serde(deny_unknown_fields)]
pub enum BottomTab {
    #[default]
    Clip,
    Instrumen,
    Efek,
    Harmony,
    Bass,
    Song,
    Rhythm,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub enum LibraryFilter {
    #[default]
    Semua,
    Instrumen,
    Efek,
    Media,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub enum KanalTab {
    #[default]
    Kanal,
    Efek,
    Routing,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub enum TimelineTool {
    #[default]
    Pointer,
    Pencil,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MixFilter {
    #[default]
    Semua,
    Track,
    Bus,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub enum PianoTool {
    #[default]
    Pointer,
    Pencil,
    Eraser,
}

#[derive(Clone, Debug)]
pub struct HistorySnapshot {
    pub project: Project,
    pub selected_track: Option<Uuid>,
    pub selected_clip: Option<Uuid>,
    pub selected_effect: Option<EffectTarget>,
}

#[derive(Clone, Debug)]
pub struct AudioDraft {
    pub initialized: bool,
    pub backend: AudioBackend,
    pub raw_input: bool,
    pub low_latency: bool,
    pub input_pair: [u16; 2],
    pub output_pair: [u16; 2],
    pub input_device: Option<String>,
    pub output_device: Option<String>,
    pub sample_rate: u32,
    pub buffer_size: u32,
    pub playback_buffer_periods: u32,
}

impl Default for AudioDraft {
    fn default() -> Self {
        let defaults = AudioSettings::default();
        Self {
            initialized: false,
            backend: defaults.backend,
            raw_input: defaults.raw_input,
            low_latency: defaults.low_latency,
            input_pair: defaults.input_pair,
            output_pair: defaults.output_pair,
            input_device: defaults.input_device,
            output_device: defaults.output_device,
            sample_rate: defaults.sample_rate,
            buffer_size: defaults.buffer_size,
            playback_buffer_periods: defaults.playback_buffer_periods,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ChordMapState {
    pub open: bool,
    pub root_pc: u8,
    pub key_minor: bool,
    pub style: MapStyle,
    pub include_borrowed: bool,
    pub include_seventh: bool,
    pub filter_function: Option<ChordFunction>,
    pub filter_family: Option<ChordFamily>,
    pub selected_node: Option<ChordId>,
    pub progression: Vec<ChordId>,
    pub options: GraphOptions,
    pub insert_bars: f64,
}

impl Default for ChordMapState {
    fn default() -> Self {
        Self {
            open: false,
            root_pc: 0,
            key_minor: false,
            style: MapStyle::default(),
            include_borrowed: true,
            include_seventh: true,
            filter_function: None,
            filter_family: None,
            selected_node: None,
            progression: Vec::new(),
            options: GraphOptions::default(),
            insert_bars: 2.0,
        }
    }
}

#[derive(Clone, Debug)]
pub struct SeparationDialogState {
    pub open: bool,
    pub source_clip: Option<Uuid>,
    pub stems: BTreeMap<String, bool>,
    pub stereo_positions: bool,
    pub mute_source: bool,
}

impl Default for SeparationDialogState {
    fn default() -> Self {
        let mut stems = BTreeMap::new();
        for name in ["Vocals", "Drums", "Bass", "Guitar", "Piano", "Other"] {
            stems.insert(name.into(), true);
        }
        Self {
            open: false,
            source_clip: None,
            stems,
            stereo_positions: true,
            mute_source: true,
        }
    }
}

#[derive(Clone, Debug)]
pub struct TranscriptionDialogState {
    pub open: bool,
    pub source_clip: Option<Uuid>,
    pub role: String,
}

impl Default for TranscriptionDialogState {
    fn default() -> Self {
        Self {
            open: false,
            source_clip: None,
            role: crate::transcription::ROLES
                .first()
                .copied()
                .unwrap_or("Melody")
                .to_string(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub enum AssistantModal {
    #[default]
    None,
    Mix,
    AutoMix,
    Master,
}

#[derive(Clone, Copy)]
pub struct ReferenceComparison {
    pub for_master: bool,
    pub playing: Option<(crate::reference_audition::ReferenceSide, f32)>,
}

#[derive(Clone, Debug, PartialEq)]
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub enum GuitarToneAction {
    Save { track: Uuid, name: String },
    Recall { track: Uuid, tone: Uuid },
    Update { track: Uuid, tone: Uuid },
    Favorite(Uuid),
    Delete(Uuid),
}

#[derive(Clone)]
pub struct TempoFitDialog {
    pub clip: Uuid,
    pub target_beats: f64,
    pub source_seconds: f64,
    pub markers: Vec<crate::audio_warp::WarpMarker>,
    pub snap_request: Option<Uuid>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TempoDetectPhase {
    Analyzing,
    Ready,
    PreparingPreview,
    Previewing,
}

pub struct TempoDetectDialog {
    pub source: crate::tempo_detection::TempoSource,
    pub analysis: Option<crate::tempo_detection::TempoAnalysis>,
    pub grid: crate::tempo_detection::TempoGrid,
    pub phase: TempoDetectPhase,
    pub message: String,
    pub tempo_map: Vec<crate::tempo::TempoPoint>,
}

pub struct DawUi {
    pub edit_revision: u64,
    pub project: Project,
    pub project_path: Option<PathBuf>,
    pub dirty: bool,
    pub selected_track: Option<Uuid>,

    // Navigation & panels
    pub workspace: WorkspaceTab,
    pub bottom_tab: BottomTab,
    pub library_filter: LibraryFilter,
    pub library_search: String,
    pub show_library: bool,
    pub show_inspector: bool,
    pub show_bottom_dock: bool,
    pub bottom_height: f32,
    pub kanal_tab: KanalTab,
    pub mix_filter: MixFilter,
    pub monitor_mono: bool,
    pub timeline_tool: TimelineTool,
    pub piano_tool: PianoTool,
    pub selected_mixer_node: Option<MixerNode>,
    pub selected_clip: Option<Uuid>,
    pub selected_effect: Option<EffectTarget>,
    pub selected_section: Option<Uuid>,
    pub selected_note_indices: BTreeSet<usize>,
    pub selected_drum_piece: usize,
    pub drum_audition_velocity: f32,
    pub param_search: String,
    pub show_all_vst_params: bool,

    // Timeline / Piano roll viewport
    pub pixels_per_beat: f32,
    pub timeline_scroll_beats: f32,
    pub snap_enabled: bool,
    pub snap_beats: f64,
    pub piano_pixels_per_beat: f32,
    pub piano_row_height: f32,
    pub piano_low_note: u8,
    pub piano_high_note: u8,
    pub quantize_grid: f64,
    pub default_note_velocity: f32,
    pub string_midi_focus: Option<(Uuid, u8)>,
    pub string_roll_mode: bool,

    // Live keyboard / computer piano
    pub keyboard_octave: i8,
    pub held_keyboard_notes: HashMap<egui::Key, (Uuid, u8)>,

    // Undo / redo history
    pub undo_stack: Vec<HistorySnapshot>,
    pub redo_stack: Vec<HistorySnapshot>,
    pub history_sources: HashSet<PathBuf>,
    frozen_clips: HashMap<Uuid, std::sync::Arc<HashSet<Uuid>>>,

    // Modals & tools
    pub audio_settings_open: bool,
    pub audio_draft: AudioDraft,
    pub tuner_open: bool,
    pub cache_open: bool,
    pub help_open: bool,
    pub assistant_modal: AssistantModal,
    pub chord_map: ChordMapState,
    pub separation_dialog: SeparationDialogState,
    pub transcription_dialog: TranscriptionDialogState,
    pub export_quality_setting: RenderQuality,
    pub export_format_setting: ExportFormat,
    pub selection_export_tail: bool,
    pub song_include_counterpoint: bool,
    pub song_curve_edit_tension: bool,

    // AI / Assistant states synced with backend *_app.rs
    pub harmony_pending: bool,
    pub harmony_preview_state: Option<HarmonyPreview>,
    pub harmony_message: String,
    pub harmony_audition: Option<Uuid>,
    pub harmony_selected_candidate: usize,
    pub harmony_previewing: bool,
    pub harmony_genre: HarmonyGenre,
    pub harmony_mood: HarmonyMood,

    pub bass_pending: bool,
    pub bass_preview_state: Option<BassPreview>,
    pub bass_message: String,
    pub bass_audition: Option<Uuid>,
    pub bass_selected_candidate: usize,
    pub bass_previewing: bool,

    pub rhythm_pending: bool,
    pub rhythm_preview_verifying: bool,
    pub rhythm_preview_state: Option<RhythmPreview>,
    pub rhythm_message_text: String,
    pub rhythm_audition: Option<Uuid>,
    pub rhythm_selected_candidate: usize,
    pub rhythm_previewing: bool,

    pub accompaniment_pending_flag: bool,
    pub accompaniment_preview_state: Option<AccompanimentPreview>,
    pub accompaniment_message: String,
    pub accompaniment_previewing: bool,
    pub song_message: String,
    pub song_variation: SectionVariation,

    pub mix_pending_flag: bool,
    pub mix_report_state: Option<MixReport>,
    pub mix_message_text: String,
    pub mix_selected_ids: BTreeSet<usize>,
    pub mix_previewing: bool,
    pub mix_preview_processed: bool,
    pub mix_applied_flag: bool,

    pub auto_mix_pending_flag: bool,
    pub auto_mix_preview_state: Option<AutoMixPreview>,
    pub auto_mix_message_text: String,
    pub auto_mix_previewing_flag: bool,
    pub auto_mix_preview_candidate: Option<usize>,
    pub auto_mix_selected_candidate: usize,

    pub master_pending_flag: bool,
    pub master_preview_state: Option<MasterPreview>,
    pub master_message_text: String,
    pub master_selected_candidate: usize,
    pub master_selected_changes: BTreeSet<usize>,
    pub master_previewing: bool,
    pub master_preview_processed: bool,
    pub master_applied_flag: bool,

    pub reference_pending_flag: bool,
    pub reference_message_text: String,
    pub reference_comparison: Option<ReferenceComparison>,
    pub saved_guitar_tones: Vec<(Uuid, String)>,
    pub favorite_guitar_tone: Option<Uuid>,
    pub tempo_fit_dialog: Option<TempoFitDialog>,
    pub tempo_fit_pending: bool,
    pub tempo_fit_message: String,
    pub tempo_detect_dialog: Option<TempoDetectDialog>,

    pub show_tempo_lane: bool,
    pub clip_clipboard: Option<crate::model::Clip>,
    pub note_clipboard: Vec<crate::model::Note>,
    pub idea_audition: Option<Uuid>,
    pub idea_preview_tracks: HashMap<Uuid, Uuid>,
    pub rename_buffer: String,
    pub status_toast: String,
}

impl Default for DawUi {
    fn default() -> Self {
        Self::new()
    }
}

impl DawUi {
    pub fn new() -> Self {
        let project = Project::new();
        let selected_track = project.tracks.first().map(|t| t.id);
        let selected_mixer_node = selected_track.map(MixerNode::Track);
        let selected_clip = project
            .tracks
            .first()
            .and_then(|t| t.clips.first().map(|c| c.id));
        Self {
            project,
            project_path: None,
            edit_revision: 0,
            dirty: false,
            selected_track,
            workspace: WorkspaceTab::Arrange,
            bottom_tab: BottomTab::Clip,
            library_filter: LibraryFilter::Semua,
            library_search: String::new(),
            show_library: false,
            show_inspector: true,
            show_bottom_dock: true,
            bottom_height: 256.0,
            kanal_tab: KanalTab::Kanal,
            mix_filter: MixFilter::Semua,
            monitor_mono: false,
            timeline_tool: TimelineTool::Pointer,
            piano_tool: PianoTool::Pointer,
            selected_mixer_node,
            selected_clip,
            selected_effect: None,
            selected_section: None,
            selected_note_indices: BTreeSet::new(),
            selected_drum_piece: 0,
            drum_audition_velocity: 0.85,
            param_search: String::new(),
            show_all_vst_params: false,
            pixels_per_beat: 28.0,
            timeline_scroll_beats: 0.0,
            snap_enabled: true,
            snap_beats: 0.5,
            piano_pixels_per_beat: 52.0,
            piano_row_height: 16.0,
            piano_low_note: 36,
            piano_high_note: 84,
            quantize_grid: 0.25,
            default_note_velocity: 0.85,
            string_midi_focus: None,
            string_roll_mode: false,
            keyboard_octave: 4,
            held_keyboard_notes: HashMap::new(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            history_sources: HashSet::new(),
            frozen_clips: HashMap::new(),
            audio_settings_open: false,
            audio_draft: AudioDraft::default(),
            tuner_open: false,
            cache_open: false,
            help_open: false,
            assistant_modal: AssistantModal::None,
            chord_map: ChordMapState::default(),
            separation_dialog: SeparationDialogState::default(),
            transcription_dialog: TranscriptionDialogState::default(),
            export_quality_setting: RenderQuality::HighQuality,
            export_format_setting: ExportFormat::Wav,
            selection_export_tail: false,
            song_include_counterpoint: false,
            song_curve_edit_tension: false,
            harmony_pending: false,
            harmony_preview_state: None,
            harmony_message: String::new(),
            harmony_audition: None,
            harmony_selected_candidate: 0,
            harmony_previewing: false,
            harmony_genre: HarmonyGenre::default(),
            harmony_mood: HarmonyMood::default(),
            bass_pending: false,
            bass_preview_state: None,
            bass_message: String::new(),
            bass_audition: None,
            bass_selected_candidate: 0,
            bass_previewing: false,
            rhythm_pending: false,
            rhythm_preview_verifying: false,
            rhythm_preview_state: None,
            rhythm_message_text: String::new(),
            rhythm_audition: None,
            rhythm_selected_candidate: 0,
            rhythm_previewing: false,
            accompaniment_pending_flag: false,
            accompaniment_preview_state: None,
            accompaniment_message: String::new(),
            accompaniment_previewing: false,
            song_message: String::new(),
            song_variation: SectionVariation::default(),
            mix_pending_flag: false,
            mix_report_state: None,
            mix_message_text: String::new(),
            mix_selected_ids: BTreeSet::new(),
            mix_previewing: false,
            mix_preview_processed: true,
            mix_applied_flag: false,
            auto_mix_pending_flag: false,
            auto_mix_preview_state: None,
            auto_mix_message_text: String::new(),
            auto_mix_previewing_flag: false,
            auto_mix_preview_candidate: None,
            auto_mix_selected_candidate: 0,
            master_pending_flag: false,
            master_preview_state: None,
            master_message_text: String::new(),
            master_selected_candidate: 0,
            master_selected_changes: BTreeSet::new(),
            master_previewing: false,
            master_preview_processed: true,
            master_applied_flag: false,
            reference_pending_flag: false,
            reference_message_text: String::new(),
            reference_comparison: None,
            saved_guitar_tones: Vec::new(),
            favorite_guitar_tone: None,
            tempo_fit_dialog: None,
            tempo_fit_pending: false,
            tempo_fit_message: String::new(),
            tempo_detect_dialog: None,
            show_tempo_lane: true,
            clip_clipboard: None,
            note_clipboard: Vec::new(),
            idea_audition: None,
            idea_preview_tracks: HashMap::new(),
            rename_buffer: String::new(),
            status_toast: String::new(),
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, audio: &AudioView) -> Vec<UiAction> {
        crate::theme::ensure_fonts_and_style(ctx);
        crate::views::show(self, ctx, audio)
    }

    pub fn replace_project(&mut self, project: Project, path: Option<PathBuf>) {
        self.frozen_clips.clear();
        self.project = project;
        self.project_path = path;
        self.dirty = false;
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.history_sources.clear();
        self.selected_track = self.project.tracks.first().map(|t| t.id);
        self.selected_mixer_node = self.selected_track.map(MixerNode::Track);
        self.selected_clip = self
            .project
            .tracks
            .first()
            .and_then(|t| t.clips.first().map(|c| c.id));
        self.selected_effect = None;
        self.selected_section = self.project.sections.first().map(|s| s.id);
        self.selected_note_indices.clear();
        self.string_midi_focus = None;
        self.harmony_preview_state = None;
        self.bass_preview_state = None;
        self.rhythm_preview_state = None;
        self.accompaniment_preview_state = None;
        self.clear_assistant_reports();
        self.idea_preview_tracks.clear();
        self.idea_audition = None;
        self.reference_pending_flag = false;
        self.reference_message_text.clear();
        self.reference_comparison = None;
        self.tempo_fit_dialog = None;
        self.tempo_fit_pending = false;
        self.tempo_fit_message.clear();
        self.tempo_detect_dialog = None;
    }

    pub fn invalidate_freeze_badges(&mut self) {
        self.frozen_clips.clear();
    }

    pub fn frozen_clips_for_track(&mut self, track: &crate::model::Track) -> Option<std::sync::Arc<HashSet<Uuid>>> {
        if track.render_cache.is_none() && track.region_caches.is_empty() { return None; }
        Some(self.frozen_clips.entry(track.id)
            .or_insert_with(|| std::sync::Arc::new(self.project.frozen_clip_ids(track))).clone())
    }

    pub fn project_changed(&mut self) {
        self.edit_revision = self.edit_revision.wrapping_add(1);
        self.invalidate_freeze_badges();
        self.dirty = true;
    }

    fn capture_snapshot(&self) -> HistorySnapshot {
        HistorySnapshot {
            project: self.project.clone(),
            selected_track: self.selected_track,
            selected_clip: self.selected_clip,
            selected_effect: self.selected_effect,
        }
    }

    fn push_bounded_snapshot(stack: &mut Vec<HistorySnapshot>, snapshot: HistorySnapshot) {
        const MAX_HISTORY_SNAPSHOTS: usize = 24;
        stack.push(snapshot);
        if stack.len() > MAX_HISTORY_SNAPSHOTS {
            while stack.len() > MAX_HISTORY_SNAPSHOTS {
                stack.remove(0);
            }
            stack.shrink_to_fit();
        }
    }

    pub fn checkpoint(&mut self) {
        let snap = self.capture_snapshot();
        Self::push_bounded_snapshot(&mut self.undo_stack, snap);
        self.redo_stack.clear();
        self.redo_stack.shrink_to_fit();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            return false;
        };
        let snap = self.capture_snapshot();
        Self::push_bounded_snapshot(&mut self.redo_stack, snap);
        self.project = prev.project;
        self.selected_track = prev.selected_track;
        self.selected_clip = prev.selected_clip;
        self.selected_effect = prev.selected_effect;
        self.selected_note_indices.clear();
        self.project_changed();
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        let snap = self.capture_snapshot();
        Self::push_bounded_snapshot(&mut self.undo_stack, snap);
        self.project = next.project;
        self.selected_track = next.selected_track;
        self.selected_clip = next.selected_clip;
        self.selected_effect = next.selected_effect;
        self.selected_note_indices.clear();
        self.project_changed();
        true
    }

    fn collect_project_cache_paths(project: &Project, dir: &Path, out: &mut HashSet<PathBuf>) {
        for track in &project.tracks {
            if let Some(cache) = &track.render_cache {
                let p = Path::new(&cache.path);
                out.insert(if p.is_absolute() {
                    p.to_path_buf()
                } else {
                    dir.join(p)
                });
            }
            for rc in &track.region_caches {
                let p = Path::new(&rc.path);
                out.insert(if p.is_absolute() {
                    p.to_path_buf()
                } else {
                    dir.join(p)
                });
            }
        }
    }

    fn collect_project_source_paths(project: &Project, dir: &Path, out: &mut HashSet<PathBuf>) {
        for track in &project.tracks {
            for clip in &track.clips {
                if let ClipContent::Audio { path, .. } = &clip.content {
                    out.insert(Project::resolve_audio_path(path, dir));
                }
            }
        }
    }

    pub fn cache_protected_paths(&self) -> HashSet<PathBuf> {
        self.cache_protected_paths_in(Path::new("."))
    }

    pub fn cache_protected_paths_in(&self, dir: &Path) -> HashSet<PathBuf> {
        let mut out = HashSet::new();
        Self::collect_project_cache_paths(&self.project, dir, &mut out);
        for snap in &self.undo_stack {
            Self::collect_project_cache_paths(&snap.project, dir, &mut out);
        }
        for snap in &self.redo_stack {
            Self::collect_project_cache_paths(&snap.project, dir, &mut out);
        }
        out
    }

    pub fn cache_source_paths(&self) -> HashSet<PathBuf> {
        self.cache_source_paths_in(Path::new("."))
    }

    pub fn cache_source_paths_in(&self, dir: &Path) -> HashSet<PathBuf> {
        let mut out = self.history_sources.clone();
        Self::collect_project_source_paths(&self.project, dir, &mut out);
        for snap in &self.undo_stack {
            Self::collect_project_source_paths(&snap.project, dir, &mut out);
        }
        for snap in &self.redo_stack {
            Self::collect_project_source_paths(&snap.project, dir, &mut out);
        }
        out
    }

    pub fn preserve_history_sources(&mut self, old_dir: &Path) {
        let mut collected = HashSet::new();
        Self::collect_project_source_paths(&self.project, old_dir, &mut collected);
        for snap in &self.undo_stack {
            Self::collect_project_source_paths(&snap.project, old_dir, &mut collected);
        }
        for snap in &self.redo_stack {
            Self::collect_project_source_paths(&snap.project, old_dir, &mut collected);
        }
        self.history_sources.extend(collected);
    }

    pub fn selected_clip_id(&self) -> Option<Uuid> {
        self.selected_clip
    }

    pub fn select_track(&mut self, id: Uuid) {
        if self.project.find_track(id).is_some() {
            self.selected_track = Some(id);
            self.selected_mixer_node = Some(MixerNode::Track(id));
            if let Some(clip_id) = self.selected_clip {
                let owns = self
                    .project
                    .find_track(id)
                    .is_some_and(|t| t.clips.iter().any(|c| c.id == clip_id));
                if !owns {
                    self.selected_clip = self
                        .project
                        .find_track(id)
                        .and_then(|t| t.clips.first().map(|c| c.id));
                }
            } else {
                self.selected_clip = self
                    .project
                    .find_track(id)
                    .and_then(|t| t.clips.first().map(|c| c.id));
            }
        }
    }

    pub fn select_clip(&mut self, id: Uuid) {
        for track in &self.project.tracks {
            if track.clips.iter().any(|c| c.id == id) {
                self.selected_track = Some(track.id);
                self.selected_mixer_node = Some(MixerNode::Track(track.id));
                self.selected_clip = Some(id);
                self.selected_note_indices.clear();
                if track.kind == TrackKind::Idea {
                    self.workspace = WorkspaceTab::Ideas;
                } else if self.workspace == WorkspaceTab::Ideas && track.idea_preview_owner.is_none() {
                    self.workspace = WorkspaceTab::Arrange;
                }
                self.show_bottom_dock = true;
                self.bottom_tab = BottomTab::Clip;
                return;
            }
        }
    }

    pub fn is_ideas_workspace(&self) -> bool {
        self.workspace == WorkspaceTab::Ideas
    }

    pub fn reveal_selected_track(&mut self) {
        let Some(id) = self.selected_track else {
            return;
        };
        let Some(track) = self.project.find_track(id) else {
            return;
        };
        if track.kind == TrackKind::Idea {
            self.workspace = WorkspaceTab::Ideas;
        } else if self.workspace == WorkspaceTab::Ideas && track.idea_preview_owner.is_none() {
            self.workspace = WorkspaceTab::Arrange;
        }
    }

    pub fn set_track_input(&mut self, id: Uuid, source: AudioInputSource) -> bool {
        if self
            .project
            .find_track(id)
            .is_some_and(|t| t.audio_input != Some(source))
        {
            self.checkpoint();
            if let Some(track) = self.project.find_track_mut(id) {
                track.audio_input = Some(source);
                self.project_changed();
                return true;
            }
        }
        false
    }

    pub fn prepare_instrument_track(&mut self, id: Uuid) {
        if self.project.find_track(id).is_some() {
            self.selected_track = Some(id);
            self.selected_mixer_node = Some(MixerNode::Track(id));
            if self.workspace == WorkspaceTab::Ideas {
                self.workspace = WorkspaceTab::Arrange;
            }
            self.show_bottom_dock = true;
            self.bottom_tab = BottomTab::Instrumen;
        }
    }

    pub fn instrument_parameters_visible(&self) -> bool {
        if self.workspace == WorkspaceTab::Ideas {
            return false;
        }
        if !self.show_bottom_dock || self.bottom_tab != BottomTab::Instrumen {
            return false;
        }
        self.selected_track
            .and_then(|id| self.project.find_track(id))
            .is_some_and(|t| t.kind == TrackKind::Midi && (t.plugin.is_some() || t.native_instrument.is_some()))
    }

    pub fn prepare_midi_recording(&mut self, id: Uuid) {
        if self.project.find_track(id).is_some() {
            self.selected_track = Some(id);
            self.selected_mixer_node = Some(MixerNode::Track(id));
            if self.workspace == WorkspaceTab::Ideas {
                self.workspace = WorkspaceTab::Arrange;
            }
            self.show_bottom_dock = true;
            self.bottom_tab = BottomTab::Clip;
        }
    }

    pub fn prepare_audio_recording(&mut self, id: Uuid) {
        if let Some(track) = self.project.find_track(id) {
            self.selected_track = Some(id);
            self.selected_mixer_node = Some(MixerNode::Track(id));
            if track.kind == TrackKind::Idea {
                self.workspace = WorkspaceTab::Ideas;
            } else if self.workspace == WorkspaceTab::Ideas {
                self.workspace = WorkspaceTab::Arrange;
            }
            self.show_bottom_dock = true;
            self.bottom_tab = BottomTab::Clip;
        }
    }

    pub fn select_effect(&mut self, target: MixerNode, effect: Uuid) {
        self.selected_mixer_node = Some(target);
        if let MixerNode::Track(id) = target {
            self.selected_track = Some(id);
        }
        self.selected_effect = Some(EffectTarget {
            node: target,
            effect,
        });
        self.show_bottom_dock = true;
        self.bottom_tab = BottomTab::Efek;
    }

    pub fn effect_parameter_target(&self) -> Option<EffectTarget> {
        let target = self.selected_effect?;
        let effects = match target.node {
            MixerNode::Track(id) => self.project.find_track(id).map(|t| &t.effects),
            MixerNode::Bus(id) => self.project.routing.find_bus(id).map(|b| &b.effects),
            MixerNode::Master => Some(&self.project.master_effects),
        }?;
        effects
            .iter()
            .any(|e| e.id == target.effect)
            .then_some(target)
    }

    pub fn export_quality(&self) -> RenderQuality {
        self.export_quality_setting
    }

    pub fn export_format(&self) -> ExportFormat {
        self.export_format_setting
    }

    pub fn sync_audio_draft(&mut self, audio: &AudioView) {
        if self.audio_draft.initialized {
            return;
        }
        self.audio_draft.initialized = true;
        self.audio_draft.backend = audio.device_backend;
        self.audio_draft.raw_input = audio.raw_input;
        self.audio_draft.low_latency = audio.low_latency;
        self.audio_draft.input_pair = audio.input_pair;
        self.audio_draft.output_pair = audio.output_pair;
        self.audio_draft.input_device =
            (!audio.input_device.is_empty()).then(|| audio.input_device.clone());
        self.audio_draft.output_device =
            (!audio.output_device.is_empty()).then(|| audio.output_device.clone());
        self.audio_draft.sample_rate = audio.sample_rate;
        self.audio_draft.buffer_size = audio.buffer_size;
        self.audio_draft.playback_buffer_periods = audio.playback_buffer_periods;
    }

    pub fn open_harmony(&mut self) {
        self.show_bottom_dock = true;
        self.bottom_tab = BottomTab::Harmony;
    }

    pub fn open_bass(&mut self) {
        self.show_bottom_dock = true;
        self.bottom_tab = BottomTab::Bass;
    }

    pub fn open_rhythm(&mut self) {
        self.show_bottom_dock = true;
        self.bottom_tab = BottomTab::Rhythm;
    }

    pub fn open_song(&mut self) {
        self.show_bottom_dock = true;
        self.bottom_tab = BottomTab::Song;
    }

    pub fn open_cache(&mut self) {
        self.cache_open = true;
    }

    // --- Harmony ---
    pub fn harmony_preview(&self) -> Option<&HarmonyPreview> {
        self.harmony_preview_state.as_ref()
    }

    pub fn harmony_audition_track(&self) -> Option<Uuid> {
        self.harmony_audition.filter(|id| {
            self.project
                .find_track(*id)
                .is_some_and(|t| t.kind == TrackKind::Midi)
        })
    }

    pub fn set_harmony_pending(&mut self, pending: bool) {
        self.harmony_pending = pending;
    }

    pub fn set_harmony_result(&mut self, result: Result<HarmonyPreview, String>) {
        self.harmony_pending = false;
        match result {
            Ok(preview) => {
                self.harmony_preview_state = Some(preview);
                self.harmony_selected_candidate = 0;
                self.harmony_message = "Harmony candidates ready".into();
            }
            Err(err) => {
                self.harmony_message = err;
            }
        }
    }

    pub fn set_harmony_previewing(&mut self, previewing: bool) {
        self.harmony_previewing = previewing;
    }

    // --- Bass ---
    pub fn bass_preview(&self) -> Option<&BassPreview> {
        self.bass_preview_state.as_ref()
    }

    pub fn bass_audition_track(&self) -> Option<Uuid> {
        self.bass_audition.filter(|id| {
            self.project
                .find_track(*id)
                .is_some_and(|t| t.kind == TrackKind::Midi)
        })
    }

    pub fn set_bass_pending(&mut self, pending: bool) {
        self.bass_pending = pending;
    }

    pub fn set_bass_result(&mut self, result: Result<BassPreview, String>) {
        self.bass_pending = false;
        match result {
            Ok(preview) => {
                self.bass_preview_state = Some(preview);
                self.bass_selected_candidate = 0;
                self.bass_message = "Bass candidates ready".into();
            }
            Err(err) => {
                self.bass_message = err;
            }
        }
    }

    pub fn set_bass_previewing(&mut self, previewing: bool) {
        self.bass_previewing = previewing;
    }

    // --- Rhythm ---
    pub fn rhythm_preview(&self) -> Option<&RhythmPreview> {
        self.rhythm_preview_state.as_ref()
    }

    pub fn rhythm_audition_track(&self) -> Option<Uuid> {
        self.rhythm_audition.filter(|id| {
            self.project
                .find_track(*id)
                .is_some_and(|t| t.kind == TrackKind::Midi)
        })
    }

    pub fn set_rhythm_pending(&mut self, pending: bool) {
        self.rhythm_pending = pending;
    }

    pub fn set_rhythm_message(&mut self, message: impl Into<String>) {
        self.rhythm_message_text = message.into();
    }

    pub fn set_rhythm_result(&mut self, result: Result<RhythmPreview, String>) {
        self.rhythm_pending = false;
        self.rhythm_preview_verifying = false;
        match result {
            Ok(preview) => {
                self.rhythm_preview_state = Some(preview);
                self.rhythm_selected_candidate = 0;
                self.rhythm_message_text = "Rhythm candidates ready".into();
            }
            Err(err) => {
                self.rhythm_message_text = err;
            }
        }
    }

    pub fn set_rhythm_preview_verifying(&mut self, verifying: bool) {
        self.rhythm_preview_verifying = verifying;
    }

    pub fn set_rhythm_previewing(&mut self, previewing: bool) {
        self.rhythm_previewing = previewing;
        if !previewing {
            self.rhythm_preview_verifying = false;
        }
    }

    // --- Accompaniment & Song ---
    pub fn set_accompaniment_pending(&mut self, pending: bool) {
        self.accompaniment_pending_flag = pending;
    }

    pub fn accompaniment_pending(&self) -> bool {
        self.accompaniment_pending_flag
    }

    pub fn accompaniment_preview(&self) -> Option<&AccompanimentPreview> {
        self.accompaniment_preview_state.as_ref()
    }

    pub fn set_accompaniment_result(&mut self, result: Result<AccompanimentPreview, String>) {
        self.accompaniment_pending_flag = false;
        match result {
            Ok(preview) => {
                self.accompaniment_preview_state = Some(preview);
                self.accompaniment_message = "Section accompaniment ready for preview/apply".into();
            }
            Err(err) => {
                self.accompaniment_message = err;
            }
        }
    }

    pub fn set_accompaniment_previewing(&mut self, previewing: bool) {
        self.accompaniment_previewing = previewing;
    }

    pub fn set_song_result(&mut self, result: Result<Uuid, String>) {
        match result {
            Ok(id) => {
                self.selected_section = Some(id);
                self.song_message = "Section duplicated".into();
            }
            Err(err) => {
                self.song_message = err;
            }
        }
    }

    // --- Mix Assistant ---
    pub fn clear_assistant_reports(&mut self) {
        self.mix_report_state = None;
        self.mix_selected_ids.clear();
        self.auto_mix_preview_state = None;
        self.master_preview_state = None;
        self.master_selected_changes.clear();
        self.mix_message_text.clear();
        self.auto_mix_message_text.clear();
        self.master_message_text.clear();
    }

    pub fn mix_applied(&self) -> bool {
        self.mix_applied_flag
    }

    pub fn mix_pending(&self) -> bool {
        self.mix_pending_flag
    }

    pub fn mix_report(&self) -> Option<&MixReport> {
        self.mix_report_state.as_ref()
    }

    pub fn mix_selected(&self) -> Vec<usize> {
        self.mix_report_state
            .iter()
            .flat_map(|report| &report.suggestions)
            .filter(|suggestion| {
                self.mix_selected_ids.contains(&suggestion.id) && !suggestion.protected(&self.project)
            })
            .map(|suggestion| suggestion.id)
            .collect()
    }

    pub fn set_mix_pending(&mut self, pending: bool) {
        self.mix_pending_flag = pending;
    }

    pub fn set_mix_result(&mut self, result: Result<MixReport, String>) {
        self.mix_pending_flag = false;
        match result {
            Ok(report) => {
                self.mix_selected_ids = report.suggestions.iter().map(|suggestion| suggestion.id).collect();
                self.mix_report_state = Some(report);
                self.mix_message_text = "Mix analysis ready".into();
            }
            Err(err) => {
                self.mix_message_text = err;
            }
        }
    }

    pub fn set_mix_message(&mut self, message: String) {
        self.mix_message_text = message;
    }

    pub fn set_mix_previewing(&mut self, previewing: bool) {
        self.mix_previewing = previewing;
    }

    pub fn set_mix_preview_mode(&mut self, processed: bool) {
        self.mix_preview_processed = processed;
    }

    pub fn set_mix_applied(&mut self, applied: bool) {
        self.mix_applied_flag = applied;
    }

    // --- Auto-Mix ---
    pub fn auto_mix_pending(&self) -> bool {
        self.auto_mix_pending_flag
    }

    pub fn auto_mix_previewing(&self) -> bool {
        self.auto_mix_previewing_flag
    }

    pub fn auto_mix_preview(&self) -> Option<&AutoMixPreview> {
        self.auto_mix_preview_state.as_ref()
    }

    pub fn auto_mix_message(&self) -> &str {
        &self.auto_mix_message_text
    }

    pub fn set_auto_mix_pending(&mut self, pending: bool) {
        self.auto_mix_pending_flag = pending;
    }

    pub fn set_auto_mix_result(&mut self, result: Result<AutoMixPreview, String>) {
        self.auto_mix_pending_flag = false;
        match result {
            Ok(preview) => {
                self.auto_mix_preview_state = Some(preview);
                self.auto_mix_selected_candidate = 0;
                self.auto_mix_message_text = "Auto Mix alternatives ready".into();
            }
            Err(err) => {
                self.auto_mix_message_text = err;
            }
        }
    }

    pub fn set_auto_mix_message(&mut self, message: String) {
        self.auto_mix_message_text = message;
    }

    pub fn set_auto_mix_previewing(&mut self, previewing: bool) {
        self.auto_mix_previewing_flag = previewing;
    }

    pub fn set_auto_mix_preview_mode(&mut self, processed: bool) {
        if !processed {
            self.auto_mix_preview_candidate = None;
        }
    }

    // --- Master Assistant ---
    pub fn master_applied(&self) -> bool {
        self.master_applied_flag
    }

    pub fn master_pending(&self) -> bool {
        self.master_pending_flag
    }

    pub fn master_preview(&self) -> Option<&MasterPreview> {
        self.master_preview_state.as_ref()
    }

    pub fn master_message(&self) -> &str {
        &self.master_message_text
    }

    pub fn set_master_pending(&mut self, pending: bool) {
        self.master_pending_flag = pending;
    }

    pub fn set_master_result(&mut self, result: Result<MasterPreview, String>) {
        self.master_pending_flag = false;
        match result {
            Ok(preview) => {
                self.master_selected_candidate = 0;
                self.master_selected_changes = preview
                    .candidates
                    .first()
                    .map(|c| (0..c.changes.len()).collect())
                    .unwrap_or_default();
                self.master_preview_state = Some(preview);
                self.master_message_text = "Mastering report ready".into();
            }
            Err(err) => {
                self.master_message_text = err;
            }
        }
    }

    pub fn set_master_message(&mut self, message: String) {
        self.master_message_text = message;
    }

    pub fn set_master_previewing(&mut self, previewing: bool) {
        self.master_previewing = previewing;
    }

    pub fn set_master_preview_mode(&mut self, processed: bool) {
        self.master_preview_processed = processed;
    }

    pub fn set_master_applied(&mut self, applied: bool) {
        self.master_applied_flag = applied;
    }

    // --- Ideas & preview instrument pairing ---
    pub fn idea_audition_track(&self) -> Option<Uuid> {
        if let Some(id) = self.idea_audition
            && let Some(track) = self.project.find_track(id)
            && track.kind == TrackKind::Midi
            && track.has_pitched_instrument()
        {
            return Some(id);
        }
        if let Some(idea) = self.selected_track
            && let Some(&mapped) = self.idea_preview_tracks.get(&idea)
            && let Some(track) = self.project.find_track(mapped)
            && track.kind == TrackKind::Midi
            && track.has_pitched_instrument()
        {
            return Some(mapped);
        }
        self.project
            .tracks
            .iter()
            .find(|t| t.kind == TrackKind::Midi && t.has_pitched_instrument())
            .map(|t| t.id)
    }

    pub fn idea_preview_instrument_target(&self, idea: Uuid) -> Option<Uuid> {
        if let Some(track) = self.project.tracks.iter().find(|t| {
            t.kind == TrackKind::Midi
                && t.idea_preview_owner == Some(idea)
                && t.clips.is_empty()
                && t.has_instrument()
        }) {
            return Some(track.id);
        }
        self.idea_preview_tracks.get(&idea).copied().filter(|id| {
            self.project.find_track(*id).is_some_and(|t| {
                t.kind == TrackKind::Midi && t.clips.is_empty() && t.has_instrument()
            })
        })
    }

    pub fn register_idea_preview_instrument(&mut self, idea: Uuid, preview: Uuid) {
        if let Some(track) = self.project.find_track_mut(preview) {
            track.idea_preview_owner = Some(idea);
        }
        self.idea_preview_tracks.insert(idea, preview);
        self.idea_audition = Some(preview);
    }

    pub fn prepare_idea_preview_instrument(&mut self, idea: Uuid, preview: Uuid) {
        self.idea_preview_tracks.insert(idea, preview);
        self.idea_audition = Some(preview);
        self.workspace = WorkspaceTab::Ideas;
        self.selected_track = Some(idea);
        self.selected_mixer_node = Some(MixerNode::Track(idea));
        if !self.selected_clip.is_some_and(|cid| {
            self.project
                .find_track(idea)
                .is_some_and(|t| t.clips.iter().any(|c| c.id == cid))
        }) {
            self.selected_clip = self
                .project
                .find_track(idea)
                .and_then(|t| t.clips.first().map(|c| c.id));
        }
    }

    // --- String roll MIDI focus ---
    pub fn active_string_midi_range(&self) -> Option<(Uuid, u8, u8, u8)> {
        let (track_id, string_idx) = self.string_midi_focus?;
        let track = self.project.find_track(track_id)?;
        let layout = track.string_layout.as_ref()?;
        let open_pitch = *layout.tuning.get(usize::from(string_idx))?;
        let max_fret = layout.max_playable_fret(string_idx)?;
        Some((track_id, string_idx, open_pitch, open_pitch.saturating_add(max_fret)))
    }

    pub fn reconcile_string_midi_focus(&mut self) {
        let valid = self
            .string_midi_focus
            .and_then(|(track_id, string_idx)| {
                let track = self.project.find_track(track_id)?;
                let layout = track.string_layout.as_ref()?;
                (usize::from(string_idx) < layout.tuning.len()).then_some((track_id, string_idx))
            });
        self.string_midi_focus = valid;
    }

    #[cfg(feature = "ui-screenshot")]
    pub fn prepare_screenshot(&mut self, view: &str) {
        match view {
            "ideas" | "01-ideas" | "02-analyzed" | "03-pretty" | "04-piano-preview" => {
                self.workspace = WorkspaceTab::Ideas;
                self.show_bottom_dock = true;
                self.bottom_tab = BottomTab::Clip;
            }
            "mixing" => {
                self.workspace = WorkspaceTab::Mixing;
                self.show_bottom_dock = true;
            }
            "tuner" => {
                self.tuner_open = true;
            }
            "chord-map" => {
                self.chord_map.open = true;
            }
            "separation" => {
                self.separation_dialog.open = true;
            }
            "transcription" => {
                self.transcription_dialog.open = true;
            }
            "mix-assistant" => {
                self.assistant_modal = AssistantModal::Mix;
            }
            "auto-mix" => {
                self.assistant_modal = AssistantModal::AutoMix;
            }
            "master" | "master-assistant" => {
                self.assistant_modal = AssistantModal::Master;
            }
            "song-accompaniment" => {
                self.workspace = WorkspaceTab::Arrange;
                self.open_song();
            }
            "06-harmony" | "harmony" => {
                self.open_harmony();
            }
            "instrument-controls" => {
                self.workspace = WorkspaceTab::Arrange;
                self.show_bottom_dock = true;
                self.bottom_tab = BottomTab::Instrumen;
            }
            _ => {
                self.workspace = WorkspaceTab::Arrange;
            }
        }
    }

    #[cfg(any(test, feature = "ui-screenshot"))]
    pub fn prepare_library_search_screenshot(&mut self, query: &str) {
        self.workspace = WorkspaceTab::Arrange;
        self.show_library = true;
        self.library_filter = LibraryFilter::Semua;
        self.library_search = if query.is_empty() {
            "EQ".into()
        } else {
            query.into()
        };
    }

    #[cfg(feature = "ui-screenshot")]
    pub fn prepare_arrangement_overview_screenshot(&mut self) {
        self.workspace = WorkspaceTab::Arrange;
        self.show_library = true;
        self.show_inspector = true;
        self.show_bottom_dock = true;
    }
}

pub fn format_beat_position(beat: f64, beats_per_bar: u8) -> String {
    let bpb = f64::from(beats_per_bar.max(1));
    let b = beat.max(0.0);
    let bar = (b / bpb).floor() as i64 + 1;
    let rem = b - ((bar - 1) as f64) * bpb;
    let beat_num = rem.floor() as i64 + 1;
    let tick = ((rem - rem.floor()) * 100.0).floor() as i64;
    format!("{bar:02}.{beat_num}.{tick:02}")
}

pub fn note_name(pitch: u8) -> String {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    let octave = (i32::from(pitch) / 12) - 1;
    let name = NAMES[usize::from(pitch % 12)];
    format!("{name}{octave}")
}

pub fn track_badge(track: &Track) -> (&'static str, egui::Color32) {
    match track.kind {
        TrackKind::Midi => {
            if matches!(
                track.native_instrument,
                Some(crate::synth::NativeInstrument::Drums(_))
            ) {
                ("DRUM", crate::theme::colors().amber)
            } else {
                ("MIDI", crate::theme::colors().purple)
            }
        }
        TrackKind::Audio => ("AUDIO", crate::theme::colors().cyan),
        TrackKind::Idea => ("IDEA", crate::theme::colors().accent),
    }
}

pub fn track_color(track: &Track) -> egui::Color32 {
    match track.kind {
        TrackKind::Midi => {
            if matches!(
                track.native_instrument,
                Some(crate::synth::NativeInstrument::Drums(_))
            ) {
                crate::theme::colors().amber
            } else {
                crate::theme::colors().purple
            }
        }
        TrackKind::Audio => crate::theme::colors().cyan,
        TrackKind::Idea => crate::theme::colors().accent,
    }
}

pub fn db_string(gain: f32) -> String {
    if gain <= 0.0001 {
        "-∞ dB".into()
    } else {
        let db = 20.0 * gain.log10();
        format!("{db:+.1} dB")
    }
}

#[test]
fn freeze_badges_reuse_validation_and_refresh_after_edit_and_undo() {
    use crate::model::{Clip, ClipContent, Note, RegionCacheKind, RegionRenderCache, TrackKind};
    let mut state = DawUi::new();
    let mut tracks = Vec::new();
    for _ in 0..12 {
        let id = state.project.add_track(TrackKind::Midi);
        tracks.push(id);
        let track = state.project.find_track_mut(id).unwrap();
        track.native_instrument = Some(crate::synth::NativeInstrument::Synth(Default::default()));
        for index in 0..16 {
            let note = Note { pitch: 60, velocity: 0.8, start_beat: 0.0, length_beats: 0.5, string_position: None };
            track.clips.push(Clip::midi("Phrase", (index * 4) as f64, 4.0, vec![note]));
        }
    }
    for &id in &tracks {
        let track = state.project.find_track(id).unwrap();
        let caches = track.clips.iter().take(4).map(|clip| RegionRenderCache {
            id: Uuid::new_v4(), kind: RegionCacheKind::Clip, path: "fixture.wav".into(), region_id: clip.id,
            signature: state.project.region_render_signature(track, RegionCacheKind::Clip, clip.id, clip.start_beat, clip.end_beat()),
            start_beat: clip.start_beat, end_beat: clip.end_beat(), render_end_beat: clip.end_beat(),
            storage: crate::cache::CacheStorage::Persistent,
        }).collect();
        state.project.find_track_mut(id).unwrap().region_caches = caches;
    }
    let visible: Vec<_> = tracks[..4].iter().map(|&id| state.project.find_track(id).unwrap().clone()).collect();
    let mut elapsed = Vec::new();
    for _ in 0..4 {
        let start = std::time::Instant::now();
        let hits = visible.iter().map(|track| {
            let ids = state.frozen_clips_for_track(track).unwrap();
            track.clips.iter().filter(|c| ids.contains(&c.id)).count()
        }).sum::<usize>();
        elapsed.push(start.elapsed());
        assert_eq!(hits, 16);
    }
    eprintln!("64 Freeze badges, first frame {:?}, following frames {:?}", elapsed[0], &elapsed[1..]);
    let original = &visible[0];
    let first_set = state.frozen_clips_for_track(original).unwrap();
    assert!(std::sync::Arc::ptr_eq(&first_set, &state.frozen_clips_for_track(original).unwrap()));
    state.checkpoint();
    if let ClipContent::Midi { notes } = &mut state.project.find_track_mut(original.id).unwrap().clips[0].content {
        notes[0].pitch += 1;
    }
    state.project_changed();
    let updated = state.project.find_track(original.id).unwrap().clone();
    let refreshed = state.frozen_clips_for_track(&updated).unwrap();
    assert!(!refreshed.contains(&updated.clips[0].id));
    assert!(refreshed.contains(&updated.clips[1].id));
    assert!(state.undo());
    assert_eq!(state.frozen_clips_for_track(original).unwrap(), first_set);
}
