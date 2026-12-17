#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
use eframe::egui;
use noctave_lab::{
    accompaniment, analysis, app_paths,
    audio::{self, AudioBackend, AudioSettings, Engine, EngineEvent},
    auto_mix, bass, cache, export, harmony,
    ideas::{self, IdeaAnalysis, IdeaPreviewMode},
    master_assistant,
    midi_expression::{MidiControl, MidiControlPoint},
    midi_io::{self, MidiInputSession, MidiMessage},
    mix_assistant,
    model::{
        self, AudioInputSource, Clip, ClipContent, MidiReplacement, Note, Project, StringPosition,
        TrackKind, TrackRenderCache,
    },
    performance::ProcessMonitor,
    plugins, rhythm, song, strings,
    tuner::TunerSettings,
    ui::{
        AudioView, DawUi, UiAction, UiAnalysis, UiIdeaPreview, UiMidiTake, UiParameter, UiPlugin,
    },
};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver},
};
use std::time::{Duration, Instant};
use uuid::Uuid;
mod mcp;
mod mcp_wire;
mod accompaniment_app;
mod audio_import;
mod auto_mix_app;
mod bass_app;
mod cache_app;
mod close_flow;
mod effect_app;
mod external_drums_app;
mod graphics;
mod harmony_app;
#[cfg(feature = "ui-screenshot")]
mod humming_guide_ui;
mod master_app;
mod midi_focus;
mod mix_app;
mod recording_count_in;
mod reference_app;
mod rhythm_app;
mod separation_app;
mod tempo_detection_app;
mod transcription_app;
mod warp_app;
mod bounce_app;

enum JobResult {
    Scan(plugins::PluginScanReport),
    Export(Result<export::ExportReport, String>),
    Analysis {
        request: Uuid,
        project: Uuid,
        track: Uuid,
        source: Uuid,
        signature: String,
        result: Result<analysis::AnalysisResult, String>,
    },
    AnalysisStack {
        request: Uuid,
        project: Uuid,
        result: Result<Vec<harmony_app::StackAnalysisItem>, String>,
    },
    Harmony {
        request: Uuid,
        project: Uuid,
        result: Result<Box<harmony::HarmonyPreview>, String>,
    },
    Bass {
        request: Uuid,
        project: Uuid,
        result: Result<Box<bass::BassPreview>, String>,
    },
    Accompaniment {
        request: Uuid,
        project: Uuid,
        result: Result<Box<accompaniment::AccompanimentPreview>, String>,
    },
    Mix {
        request: Uuid,
        project: Uuid,
        result: Result<Box<mix_assistant::MixReport>, String>,
    },
    AutoMix {
        request: Uuid,
        project: Uuid,
        result: Result<Box<auto_mix::AutoMixPreview>, String>,
    },
    Master {
        request: Uuid,
        project: Uuid,
        result: Result<Box<master_assistant::MasterPreview>, String>,
    },
    ReferenceAnalyzed {
        project: Uuid,
        for_master: bool,
        result: Result<mix_assistant::ReferenceProfile, String>,
    },
    ReferenceReady {
        request: Uuid,
        result: Result<noctave_lab::reference_audition::ReferenceAudition, String>,
    },
    TempoFitReady {
        request: Uuid,
        directory: PathBuf,
        result: Result<noctave_lab::audio_warp::PreparedWarp, String>,
    },
    TempoDetected {
        request: Uuid,
        result: Result<noctave_lab::tempo_detection::TempoAnalysis, String>,
    },
    TempoPreviewReady {
        request: Uuid,
        result: Result<noctave_lab::reference_audition::SampleAudition, String>,
    },
    Bounce(PathBuf, Result<bounce_app::PreparedBounce, String>),
    WarpSnap { request: Uuid, marker: usize, result: Result<f64, String> },
    Freeze {
        session: Uuid,
        project: Uuid,
        track: Uuid,
        signature: String,
        region: Option<cache_app::RegionJobMeta>,
        auto: bool,
        cancelled: bool,
        record: Option<cache::OwnedCacheRecord>,
        usage: (u64, usize),
        result: Result<f64, String>,
    },
    Rhythm {
        request: Uuid,
        project: Uuid,
        source: Uuid,
        source_signature: String,
        input_signature: String,
        result: Result<rhythm_app::RhythmOutcome, String>,
    },
    CacheMaintenance {
        session: Uuid,
        result: Result<cache_app::MaintenanceResult, String>,
    },
}
enum SnapshotAction {
    ExternalDrums(external_drums_app::DrumRackRequest),
    GuitarTone { project: Uuid, track: Uuid, capture: effect_app::ToneCapture },
    Bounce { project: Uuid, clip: Uuid },
    Save(PathBuf),
    Export(PathBuf, export::ExportFormat),
    ExportBundle(PathBuf, export::ExportKind, export::ExportOptions),
    Recovery(PathBuf),
    Freeze(Uuid, Option<cache_app::RegionJobMeta>),
    Mix,
    AutoMix,
    AutoMixPreview(Option<usize>),
    AutoMixApply(usize),
    MixPreview(bool),
    MixApply(Vec<usize>),
    Master(bool),
    MasterPreview(Option<usize>, Vec<usize>),
    MasterApply(usize, Vec<usize>),
    ReferenceComparison(Uuid),
    CancelledMix,
    AutoFreeze {
        track: Uuid,
        signature: String,
        region: Option<cache_app::RegionJobMeta>,
    },
    CloseCheck,
}
struct MidiTake {
    track: Uuid,
    start: f64,
    notes: Vec<Note>,
    controls: Vec<MidiControlPoint>,
    active: HashMap<u8, (f64, f32)>,
    positions: HashMap<u8, StringPosition>,
    started_at: Instant,
    original_cache: Option<TrackRenderCache>,
}

impl MidiTake {
    fn preview(&self, end: f64) -> UiMidiTake {
        let end = end.max(self.start);
        let mut notes = self.notes.clone();
        notes.extend(self.active.iter().map(|(&pitch, &(start, velocity))| Note {
            string_position: self.positions.get(&pitch).copied(),
            pitch,
            start_beat: (start - self.start).max(0.0),
            length_beats: (end - start).max(0.02),
            velocity,
        }));
        notes.sort_by(|a, b| {
            a.start_beat
                .total_cmp(&b.start_beat)
                .then(a.pitch.cmp(&b.pitch))
        });
        let mut held_notes: Vec<_> = self.active.keys().copied().collect();
        held_notes.sort_unstable();
        UiMidiTake {
            track: self.track,
            start_beat: self.start,
            length_beats: notes
                .iter()
                .map(|note| note.start_beat + note.length_beats)
                .fold((end - self.start).max(0.25), f64::max),
            notes,
            held_notes,
        }
    }
    fn beat_at(
        &self,
        current_beat: f64,
        project: &Project,
        captured_at: Option<Instant>,
        now: Instant,
    ) -> Option<f64> {
        if captured_at.unwrap_or(now) < self.started_at {
            return None;
        }
        Some(
            captured_at
                .map(|at| {
                    project.advance_beats(
                        current_beat,
                        -now.saturating_duration_since(at).as_secs_f64(),
                    )
                })
                .unwrap_or(current_beat)
                .max(self.start),
        )
    }
    fn capture(&mut self, pitch: u8, velocity: f32, on: bool, beat: f64) {
        self.capture_positioned(pitch, velocity, on, beat, None);
    }
    fn capture_positioned(
        &mut self,
        pitch: u8,
        velocity: f32,
        on: bool,
        beat: f64,
        position: Option<StringPosition>,
    ) {
        if on {
            if let Some((start, old_velocity)) = self.active.insert(pitch, (beat, velocity)) {
                self.finish_note(pitch, start, old_velocity, beat);
            }
            if let Some(position) = position {
                self.positions.insert(pitch, position);
            } else {
                self.positions.remove(&pitch);
            }
        } else if let Some((start, velocity)) = self.active.remove(&pitch) {
            self.finish_note(pitch, start, velocity, beat);
        }
    }
    fn finish_note(&mut self, pitch: u8, start: f64, velocity: f32, end: f64) {
        self.notes.push(Note {
            string_position: self.positions.remove(&pitch),
            pitch,
            start_beat: (start - self.start).max(0.0),
            length_beats: (end - start).max(0.02),
            velocity,
        });
    }
    fn finish(&mut self, end: f64) {
        for (pitch, (start, velocity)) in std::mem::take(&mut self.active) {
            self.finish_note(pitch, start, velocity, end);
        }
        self.notes.sort_by(|a, b| {
            a.start_beat
                .total_cmp(&b.start_beat)
                .then(a.pitch.cmp(&b.pitch))
        });
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
enum NoteSource {
    Ui,
    Midi(u8),
}

/// Input sources may share a pitch, but one source's release must not silence
/// a key that another source/channel still holds on the same instrument.
#[derive(Default)]
struct LiveNotes {
    held: HashMap<(Uuid, NoteSource, u8), usize>,
}
impl LiveNotes {
    fn press(&mut self, track: Uuid, source: NoteSource, pitch: u8) {
        *self.held.entry((track, source, pitch)).or_default() += 1;
    }
    /// True only when the track/pitch voice has no remaining held references.
    fn release(&mut self, track: Uuid, source: NoteSource, pitch: u8) -> bool {
        let key = (track, source, pitch);
        let Some(count) = self.held.get_mut(&key) else {
            return false;
        };
        if *count > 1 {
            *count -= 1;
        } else {
            self.held.remove(&key);
        }
        !self
            .held
            .keys()
            .any(|(id, _, note)| *id == track && *note == pitch)
    }
    fn pitches(&self) -> Vec<(Uuid, u8)> {
        let mut notes: Vec<_> = self
            .held
            .keys()
            .map(|(track, _, pitch)| (*track, *pitch))
            .collect();
        notes.sort_unstable();
        notes.dedup();
        notes
    }
    fn release_channel(&mut self, track: Uuid, channel: u8) -> Vec<u8> {
        let before = self.pitches();
        self.held
            .retain(|(id, source, _), _| *id != track || *source != NoteSource::Midi(channel));
        before
            .into_iter()
            .filter_map(|(id, pitch)| {
                (id == track
                    && !self.held.keys().any(|(held_track, _, held_pitch)| {
                        *held_track == track && *held_pitch == pitch
                    }))
                .then_some(pitch)
            })
            .collect()
    }
}

struct CloseRequest {
    started: Instant,
    barrier: Option<crossbeam_channel::Receiver<()>>,
}

struct FinishedAudioTake {
    track: Uuid,
    path: PathBuf,
    start: f64,
    frames: u64,
}
struct AudioRecordingBatch {
    pending: HashSet<Uuid>,
    completed: Vec<FinishedAudioTake>,
    failures: Vec<String>,
    recording_offset_ms: f64,
}
impl CloseRequest {
    fn complete(&self) -> bool {
        self.barrier.as_ref().is_none_or(|rx| {
            matches!(
                rx.try_recv(),
                Ok(()) | Err(crossbeam_channel::TryRecvError::Disconnected)
            )
        }) || self.started.elapsed() >= Duration::from_secs(2)
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct MidiPreferences {
    input_name: Option<String>,
    auto_connect: bool,
}
impl Default for MidiPreferences {
    fn default() -> Self {
        Self {
            input_name: None,
            auto_connect: true,
        }
    }
}
fn preferred_midi_port(
    ports: &[midi_io::MidiPort],
    preferences: &MidiPreferences,
) -> Option<usize> {
    if !preferences.auto_connect {
        return None;
    }
    preferences
        .input_name
        .as_ref()
        .and_then(|name| ports.iter().position(|p| &p.name == name))
        .or_else(|| (preferences.input_name.is_none() && ports.len() == 1).then_some(0))
}

#[derive(Default)]
struct AnalysisJobs {
    active: Option<(Uuid, Arc<AtomicBool>)>,
}
#[derive(Clone, Copy)]
struct IdeaPreviewSession {
    request: Uuid,
    source: Uuid,
    mode: IdeaPreviewMode,
    position: f64,
    playing: bool,
    harmony: bool,
    bass: bool,
    rhythm: bool,
    mix: bool,
    auto_mix: bool,
    master: bool,
}
impl AnalysisJobs {
    fn pending(&self) -> bool {
        self.active.is_some()
    }
    fn start(&mut self) -> (Uuid, Arc<AtomicBool>) {
        self.cancel();
        let request = Uuid::new_v4();
        let cancelled = Arc::new(AtomicBool::new(false));
        self.active = Some((request, Arc::clone(&cancelled)));
        (request, cancelled)
    }
    fn cancel(&mut self) -> bool {
        if let Some((_, cancelled)) = self.active.take() {
            cancelled.store(true, Ordering::Relaxed);
            true
        } else {
            false
        }
    }
    /// Old jobs cannot clear the pending state or publish over a newer request.
    fn finish(&mut self, request: Uuid) -> bool {
        if self.active.as_ref().is_some_and(|(id, _)| *id == request) {
            let (_, cancelled) = self.active.take().unwrap();
            !cancelled.load(Ordering::Relaxed)
        } else {
            false
        }
    }
}
impl Drop for AnalysisJobs {
    fn drop(&mut self) {
        self.cancel();
    }
}
enum RecoveryChoice {
    Recover,
    OpenSaved,
    Cancel,
}

struct App {
    remote: Option<mcp::Link>,
    ui: DawUi,
    engine: Option<Engine>,
    settings: AudioSettings,
    tuner_settings: TunerSettings,
    performance: ProcessMonitor,
    playback_start: f64,
    runtime_root: PathBuf,
    signature_tone_path: PathBuf,
    directory: PathBuf,
    inputs: Vec<String>,
    outputs: Vec<String>,
    audio_browser_backend: AudioBackend,
    asio_panel_device: Option<cpal::Device>,
    opening_audio: Option<Receiver<Result<Engine, String>>>,
    audio_restart: Option<CloseRequest>,
    audio_error: Option<String>,
    audio_restart_attempts: u8,
    audio_restart_last: Option<Instant>,
    plugins: Vec<plugins::PluginDescriptor>,
    browser_plugins: std::sync::Arc<[UiPlugin]>,
    parameters: Vec<UiParameter>,
    instrument_outputs: HashMap<Uuid, Vec<plugins::InstrumentOutputPort>>,
    parameter_track: Option<Uuid>,
    last_instrument_edit: Option<(Uuid, Uuid, u32, Instant)>,
    effect_controls: effect_app::EffectRuntime,
    jobs: Vec<Receiver<JobResult>>,
    render_cancellations: Vec<Arc<AtomicBool>>,
    scan_running: bool,
    export_running: bool,
    export_cancellation: Option<Arc<AtomicBool>>,
    export_progress: Option<Receiver<export::ExportPhase>>,
    message: String,
    midi: Option<MidiInputSession>,
    midi_ports: Vec<midi_io::MidiPort>,
    midi_selected: Option<usize>,
    sustained: HashSet<(Uuid, u8)>,
    live_midi_controls: HashMap<Uuid, [MidiControl; MidiControl::COUNT]>,
    deferred: HashMap<(Uuid, u8, u8), usize>,
    live_notes: LiveNotes,
    takes: HashMap<Uuid, MidiTake>,
    pending_recording: Option<recording_count_in::PendingRecording>,
    audio_recording_batch: Option<AudioRecordingBatch>,
    saved_loop: Option<[f64; 2]>,
    loopback_request: Option<(Uuid, AudioSettings)>,
    loopback_result: Option<Result<noctave_lab::recording_timing::LoopbackMeasurement, String>>,
    snapshot: Option<SnapshotAction>,
    after_save: Option<UiAction>,
    last_autosave: Instant,
    last_parameters: Instant,
    sync_needed: bool,
    closing: bool,
    close_request: Option<CloseRequest>,
    close_prompt: bool,
    close_check_pending: bool,
    close_check_started: Option<Instant>,
    close_after_save: bool,
    close_recovery_error: Option<String>,
    pending_editors: HashMap<Uuid, (String, String)>,
    midi_preferences: MidiPreferences,
    last_midi_discovery: Instant,
    metronome: bool,
    note_routes: HashMap<(u8, u8), Vec<Vec<Uuid>>>,
    string_midi_focus: Option<(Uuid, u8, u8, u8)>,
    last_midi_drops: u64,
    last_snapshot_error: Option<String>,
    idea_preview: Option<IdeaPreviewSession>,
    library_render: Option<(Uuid, std::sync::mpsc::Receiver<Result<noctave_lab::reference_audition::SampleAudition,String>>)> ,
    reference_jobs: AnalysisJobs,
    tempo_fit_jobs: AnalysisJobs,
    tempo_detection_jobs: AnalysisJobs,
    analysis_jobs: AnalysisJobs,
    harmony_jobs: AnalysisJobs,
    bass_jobs: AnalysisJobs,
    mix_jobs: AnalysisJobs,
    auto_mix_jobs: AnalysisJobs,
    master_jobs: AnalysisJobs,
    applied_master: Option<master_app::AppliedMaster>,
    applied_mix: Option<mix_app::AppliedMix>,
    rhythm_jobs: AnalysisJobs,
    separation: separation_app::SeparationRuntime,
    transcription: transcription_app::TranscriptionRuntime,
    rhythm_preview_checkpoint: Option<rhythm_app::RhythmPreviewCheckpoint>,
    cache_runtime: cache_app::CacheRuntime,
    freezing: HashSet<Uuid>,
    #[cfg(feature = "ui-screenshot")]
    screenshot_frames: u32,
}

fn idea_source(project: &Project, track: Uuid, selected: Option<Uuid>) -> Option<Clip> {
    let track = project
        .find_track(track)
        .filter(|track| track.kind == TrackKind::Idea)?;
    track
        .clips
        .iter()
        .find(|clip| Some(clip.id) == selected && matches!(clip.content, ClipContent::Audio { .. }))
        .or_else(|| {
            track
                .clips
                .iter()
                .rev()
                .find(|clip| matches!(clip.content, ClipContent::Audio { .. }))
        })
        .cloned()
}

fn idea_owner(project: &Project, source: Uuid) -> Option<&model::Track> {
    project.tracks.iter().find(|track| {
        track.kind == TrackKind::Idea
            && track
                .clips
                .iter()
                .any(|clip| clip.id == source && matches!(clip.content, ClipContent::Audio { .. }))
    })
}

fn valid_idea_analysis(project: &Project, source: Uuid) -> Option<&IdeaAnalysis> {
    let track = idea_owner(project, source)?;
    let clip = project.find_clip(source)?;
    project
        .raw_idea(source)?
        .analysis
        .as_ref()
        .filter(|analysis| {
            analysis.detector_version == ideas::DETECTOR_VERSION
                && analysis.signature
                    == ideas::source_signature(
                        project,
                        clip,
                        track.role.as_deref().unwrap_or("melody"),
                    )
        })
}

fn idea_preview_project(
    project: &Project,
    source: Uuid,
    mode: IdeaPreviewMode,
    target: Option<Uuid>,
) -> Result<Project, String> {
    let source_track = idea_owner(project, source).ok_or("Select a recorded idea source")?;
    let clip = project
        .find_clip(source)
        .ok_or("Idea source no longer exists")?
        .clone();
    let mut preview = project.clone();
    preview.loop_region = None;
    for track in &mut preview.tracks {
        track.muted = true;
        track.solo = false;
        track.armed = false;
        track.monitor = false;
    }
    match mode {
        IdeaPreviewMode::Raw => {
            let track = preview.find_track_mut(source_track.id).unwrap();
            track.muted = false;
            track.render_cache = None;
            track.clips = vec![clip];
        }
        IdeaPreviewMode::Interpreted => {
            let analysis = valid_idea_analysis(project, source)
                .ok_or("Source changed; analyze the idea again")?;
            if analysis.notes.is_empty() {
                return Err("This idea has no interpreted notes to audition".into());
            }
            let target = target
                .and_then(|id| preview.find_track_mut(id))
                .filter(|track| track.kind == TrackKind::Midi && track.has_pitched_instrument())
                .ok_or("Choose a MIDI instrument for phrase audition")?;
            target.muted = false;
            target.render_cache = None;
            let mut midi = Clip::midi(
                "Idea phrase preview",
                clip.start_beat,
                clip.length_beats,
                analysis.notes.clone(),
            );
            midi.source_clip = Some(source);
            target.clips = vec![midi];
        }
    }
    preview.prune_raw_ideas();
    preview.validate()?;
    Ok(preview)
}

impl App {
    fn new(_cc: &eframe::CreationContext<'_>, initial: Option<PathBuf>) -> Self {
        #[cfg(feature = "ui-screenshot")]
        if let Some(state) = &_cc.wgpu_render_state {
            let adapter = state.adapter.get_info();
            eprintln!(
                "DAW UI adapter: {} · {:?} · {:?}",
                adapter.name, adapter.backend, adapter.device_type
            );
        }
        let application = std::env::current_exe()
            .ok()
            .and_then(|path| path.parent().map(Path::to_path_buf));
        let launch_root = std::env::current_dir()
            .ok()
            .or_else(|| application.clone())
            .unwrap_or_else(|| PathBuf::from("."));
        let runtime_root = application.as_deref()
            .and_then(app_paths::installed_data_dir)
            .unwrap_or_else(|| launch_root.clone());
        let mut settings: AudioSettings = std::fs::read(runtime_root.join("audio-settings.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let tuner_settings = load_tuner_settings(&runtime_root.join("tuner-settings.json"));
        let (inputs, outputs) =
            audio::device_names_for_backend(settings.backend).unwrap_or_default();
        let audio_browser_backend = settings.backend;
        let offline_screenshot =
            cfg!(feature = "ui-screenshot") && std::env::var_os("DAW_SCREENSHOT_OFFLINE").is_some();
        #[cfg(windows)]
        let opening_audio = if offline_screenshot
            || (cfg!(feature = "ui-screenshot")
                && ["DAW_TEST_CLOSE", "DAW_TEST_AUDIO_SETTINGS", "DAW_SCREENSHOT_VIEW"]
                    .iter().any(|key| std::env::var_os(key).is_some()))
        {
            None
        } else {
            let (ready, receiver) = mpsc::sync_channel(1);
            let requested = settings.clone();
            let ctx = _cc.egui_ctx.clone();
            std::thread::Builder::new().name("Audio device startup".into()).spawn(move || {
                let _ = ready.send(Engine::new(requested));
                ctx.request_repaint();
            }).ok().map(|_| receiver)
        };
        #[cfg(not(windows))]
        let opening_audio = None;
        let (engine, message): (Option<Engine>, String) = if offline_screenshot {
            (None, "Offline UI validation fixture".into())
        } else if opening_audio.is_some() {
            (None, "Opening audio devices… You can edit while audio starts.".into())
        } else {
            match Engine::new(settings.clone()) {
                Ok(e) => (
                    Some(e),
                    "Ready. Add a track, import audio, or scan VST3 instruments.".into(),
                ),
                Err(e) => (
                    None,
                    format!("Audio unavailable: {e}. Open Audio settings to retry."),
                ),
            }
        };
        if let Some(engine) = &engine {
            settings = engine.settings.clone();
        }
        let directory = runtime_root
            .join("sessions")
            .join(Uuid::new_v4().to_string());
        let _ = std::fs::create_dir_all(directory.join("assets/audio"));
        let cached_scan = std::fs::read(runtime_root.join("plugins-cache.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<plugins::PluginScanReport>(&b).ok());
        let needs_initial_scan = cached_scan.is_none();
        let mut plugins = cached_scan.map_or_else(Vec::new, |report| report.plugins);
        plugins::prioritize_bundled_instruments(&mut plugins);
        let audio_error = (engine.is_none() && opening_audio.is_none() && !offline_screenshot)
            .then(|| message.clone());
        if !offline_screenshot { noctave_lab::views::preferences::initialize(&_cc.egui_ctx,&runtime_root); }
        let mut app = Self {
            ui: DawUi::new(),
            engine,
            settings,
            tuner_settings,
            performance: ProcessMonitor::new(),
            playback_start: 0.0,
            runtime_root: runtime_root.clone(),
            signature_tone_path: std::env::var_os("LOCALAPPDATA")
                .map(|root| PathBuf::from(root).join("Noctave Lab"))
                .unwrap_or_else(|| runtime_root.clone())
                .join(noctave_lab::guitar_tones::SIGNATURE_FILE),
            directory,
            inputs,
            outputs,
            audio_browser_backend,
            asio_panel_device: None,
            opening_audio,
            audio_restart: None,
            audio_error,
            audio_restart_attempts: 0,
            audio_restart_last: None,
            browser_plugins: browser_plugins(&plugins),
            plugins,
            parameters: Vec::new(),
            instrument_outputs: HashMap::new(),
            parameter_track: None,
            last_instrument_edit: None,
            effect_controls: effect_app::EffectRuntime::default(),
            jobs: Vec::new(),
            render_cancellations: Vec::new(),
            scan_running: false,
            export_running: false,
            export_cancellation: None,
            export_progress: None,
            message,
            midi: None,
            midi_ports: midi_io::input_ports().unwrap_or_default(),
            midi_selected: None,
            sustained: HashSet::new(),
            live_midi_controls: HashMap::new(),
            deferred: HashMap::new(),
            live_notes: LiveNotes::default(),
            takes: HashMap::new(),
            pending_recording: None,
            audio_recording_batch: None,
            saved_loop: None,
            loopback_request: None,
            loopback_result: None,
            snapshot: None,
            after_save: None,
            last_autosave: Instant::now(),
            last_parameters: Instant::now(),
            sync_needed: true,
            closing: false,
            close_request: None,
            close_prompt: false,
            close_check_pending: false,
            close_check_started: None,
            close_after_save: false,
            close_recovery_error: None,
            pending_editors: HashMap::new(),
            midi_preferences: std::fs::read(runtime_root.join("midi-settings.json"))
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default(),
            last_midi_discovery: Instant::now(),
            metronome: false,
            note_routes: HashMap::new(),
            string_midi_focus: None,
            last_midi_drops: 0,
            last_snapshot_error: None,
            idea_preview: None,
            library_render: None,
            reference_jobs: AnalysisJobs::default(),
            tempo_fit_jobs: AnalysisJobs::default(),
            tempo_detection_jobs: AnalysisJobs::default(),
            analysis_jobs: AnalysisJobs::default(),
            harmony_jobs: AnalysisJobs::default(),
            bass_jobs: AnalysisJobs::default(),
            mix_jobs: AnalysisJobs::default(),
            auto_mix_jobs: AnalysisJobs::default(),
            master_jobs: AnalysisJobs::default(),
            applied_master: None,
            applied_mix: None,
            rhythm_jobs: AnalysisJobs::default(),
            separation: separation_app::SeparationRuntime::default(),
            transcription: transcription_app::TranscriptionRuntime::default(),
            rhythm_preview_checkpoint: None,
            cache_runtime: cache_app::CacheRuntime::default(),
            remote: None,
            freezing: HashSet::new(),
            #[cfg(feature = "ui-screenshot")]
            screenshot_frames: 0,
        };
        app.remote = mcp::Link::start(&_cc.egui_ctx);
        if let Some(path) = initial {
            app.load_project(&launch_root.join(path));
        }
        app.refresh_guitar_tones();
        #[cfg(feature = "ui-screenshot")]
        if std::env::var_os("DAW_TEST_CLOSE").is_some() {
            let track = app.ui.project.add_track(TrackKind::Midi);
            app.ui
                .project
                .find_track_mut(track)
                .unwrap()
                .clips
                .push(Clip::midi("Close test", 0.0, 4.0, Vec::new()));
            app.ui.project_changed();
            if std::env::var_os("DAW_TEST_CLOSE_EDITOR").is_some() {
                for track in &app.ui.project.tracks {
                    if let Some(plugin) = &track.plugin {
                        app.pending_editors
                            .insert(track.id, (plugin.path.clone(), plugin.class_id.clone()));
                    }
                }
            }
        }
        if offline_screenshot {
            app.midi_preferences.auto_connect = false;
        }
        if let Some(index) = preferred_midi_port(&app.midi_ports, &app.midi_preferences) {
            app.connect_midi(Some(index), false);
        }
        #[cfg(feature = "ui-screenshot")]
        if let Ok(view) = std::env::var("DAW_SCREENSHOT_VIEW") {
            app.ui.prepare_screenshot(&view);
            if offline_screenshot && view == "instrument-controls"
                && let Some(path) = std::env::var_os("DAW_SCREENSHOT_INSTRUMENT_PARAMETERS")
                && let Ok(bytes) = std::fs::read(path)
                && let Ok(parameters) = serde_json::from_slice::<Vec<noctave_lab::plugins::PluginParameter>>(&bytes)
            {
                app.parameters = parameters.into_iter().map(|p| UiParameter {
                    id: p.id, name: p.name, value: p.value, read_only: p.read_only, can_automate: p.can_automate,
                    step_count: p.step_count, pending: false, default_value: p.default, display: p.display, unit: p.unit,
                }).collect();
                app.parameter_track = app.ui.selected_track;
            }
            if offline_screenshot && view == "song-accompaniment" {
                app.ui.project.sections = vec![
                    model::SongSection::new("Verse", 0.0, 16.0),
                    model::SongSection::new("Chorus", 16.0, 16.0),
                ];
                app.ui.project.sections[0].design.energy = 0.25;
                app.ui.project.sections[0].design.bass_activity = 0.30;
                app.ui.project.sections[0].design.drum_activity = 0.25;
                app.ui.project.sections[1].design.energy = 0.85;
                app.ui.project.sections[1].design.bass_activity = 0.85;
                app.ui.project.sections[1].design.drum_activity = 0.85;
                app.ui.open_song();
                app.ui.set_accompaniment_result(accompaniment::generate(
                    &app.ui.project,
                    &accompaniment::AccompanimentSettings::default(),
                ));
            }
            if offline_screenshot && let Ok(stage) = std::env::var("DAW_SCREENSHOT_GUIDE") {
                app.prepare_humming_guide(&stage);
            }
            if offline_screenshot && let Some(source) = std::env::var_os("DAW_TEST_IMPORT_WAV") {
                app.import_audio_path(Path::new(&source));
            }
            if view == "mix-assistant" {
                app.request_mix_analysis();
            }
            if view == "auto-mix" {
                if offline_screenshot {
                    let result = auto_mix::generate_cancellable(
                        &app.ui.project,
                        &app.directory,
                        &AtomicBool::new(false),
                    );
                    app.ui.set_auto_mix_result(result);
                } else {
                    app.request_auto_mix();
                }
            }
            if view == "mastering" {
                if offline_screenshot {
                    let result = master_assistant::generate_cancellable(
                        &app.ui.project,
                        &app.directory,
                        &AtomicBool::new(false),
                    );
                    app.ui.set_master_result(result);
                } else {
                    app.request_master(true);
                }
            }
            if view == "harmony" {
                app.generate_harmony();
            }
            if view == "bass" {
                app.generate_bass();
            }
            if view == "rhythm" {
                app.start_rhythm_task(rhythm_app::RhythmTask::Generate);
            }
            if (view == "playback" || view == "recording")
                && let Some(track) = app.ui.selected_track
            {
                if view == "recording" {
                    if let Some(target) = app.ui.project.find_track_mut(track) {
                        target.armed = true;
                    }
                    app.begin_recording(track, app.position(), Instant::now());
                    app.route_midi_events(
                        [(60, 0.55), (64, 0.45)]
                            .into_iter()
                            .map(|(pitch, velocity)| midi_io::MidiEvent {
                                timestamp_micros: 0,
                                received_at: Instant::now(),
                                message: MidiMessage::NoteOn {
                                    channel: 0,
                                    pitch,
                                    velocity,
                                },
                            })
                            .collect(),
                    );
                    app.message="Validation fixture · simulated MIDI input, not a hardware-controller recording".into();
                } else if app.engine.is_some() {
                    app.sync();
                    let engine = app.engine.as_ref().unwrap();
                    engine.seek(2.0);
                    engine.play();
                }
            }
        }
        if needs_initial_scan && !offline_screenshot && std::env::var_os("DAW_SCREENSHOT_VIEW").is_none() {
            app.perform(UiAction::ScanPlugins);
        }
        app
    }
    fn config_path(&self, file_name: &str) -> PathBuf {
        self.runtime_root.join(file_name)
    }
    fn set_tuner_settings(&mut self, settings: TunerSettings) {
        let settings = settings.sanitized();
        if settings == self.tuner_settings {
            return;
        }
        self.tuner_settings = settings;
        if let Some(engine) = &self.engine {
            engine.set_tuner(settings);
        }
        // Retain calibration/source, while every launch starts with the tuner
        // off until its panel is opened. These preferences are not project data.
        let saved = TunerSettings {
            enabled: false,
            ..settings
        };
        if let Err(error) = std::fs::write(
            self.config_path("tuner-settings.json"),
            serde_json::to_vec_pretty(&saved).unwrap_or_default(),
        ) {
            self.message = format!("Tuner changed; preferences could not be saved: {error}");
        }
    }
    fn file_dialog(&self) -> rfd::FileDialog {
        rfd::FileDialog::new().set_directory(
            self.ui
                .project_path
                .as_ref()
                .and_then(|path| path.parent())
                .unwrap_or(&self.runtime_root),
        )
    }
    fn position(&self) -> f64 {
        self.engine
            .as_ref()
            .map(|e| e.status().position_beats)
            .unwrap_or(0.0)
    }

    fn poll_opening_audio(&mut self) {
        let result = match self.opening_audio.as_ref().map(Receiver::try_recv) {
            None | Some(Err(mpsc::TryRecvError::Empty)) => return,
            Some(Err(mpsc::TryRecvError::Disconnected)) => Err("Audio startup worker stopped".into()),
            Some(Ok(result)) => result,
        };
        self.opening_audio = None;
        if self.closing || self.close_request.is_some() {
            return;
        }
        match result {
            Ok(engine) => {
                engine.set_tuner(self.tuner_settings);
                self.settings = engine.settings.clone();
                self.engine = Some(engine);
                self.audio_error = None;
                self.sync_needed = true;
                if self.message.starts_with("Opening audio devices") {
                    self.message = "Audio ready".into();
                }
            }
            Err(error) => {
                let message = format!("Audio unavailable: {error}. Open Audio settings to retry.");
                self.audio_error = Some(message.clone());
                self.message = message;
            }
        }
    }
    fn set_instrument_parameter(&mut self, track: Uuid, id: u32, value: f64) {
        if !(0.0..=1.0).contains(&value) || self.parameter_track != Some(track) {
            return;
        }
        let Some(index) = self.parameters.iter().position(|p| p.id == id && !p.read_only) else {
            return;
        };
        let Some(track_model) = self.ui.project.find_track(track) else { return };
        let Some(plugin) = &track_model.plugin else { return };
        if plugin.parameters.get(&id) == Some(&value) {
            return;
        }
        let factory_program = self.parameters[index].step_count > 0
            && matches!(self.parameters[index].name.as_str(), "Factory Preset" | "Legacy Factory Preset")
            && plugins::is_bundled_instrument(&plugin.name);
        let project = self.ui.project.id;
        let now = Instant::now();
        if !self.last_instrument_edit.is_some_and(|(p, t, i, time)| {
            (p, t, i) == (project, track, id) && now.duration_since(time) < Duration::from_millis(500)
        }) {
            self.ui.checkpoint();
        }
        let target = self.ui.project.find_track_mut(track).unwrap();
        let plugin = target.plugin.as_mut().unwrap();
        if factory_program {
            plugin.parameters.clear();
        }
        plugin.parameters.insert(id, value);
        target.render_cache = None;
        self.last_instrument_edit = Some((project, track, id, now));
        self.parameters[index].value = value;
        self.parameters[index].pending = self.engine.is_some();
        self.ui.project_changed();
        self.sync_needed = true;
    }

    fn sync(&mut self) {
        self.ui.invalidate_freeze_badges();
        // History/imports can still contain a 0.18 rack. Normalize before the
        // worker sees it so undo/load cannot recreate one instrument per pad.
        match noctave_lab::external_drum_rack::upgrade_shared_racks(&mut self.ui.project) {
            Ok(true) => self.ui.project_changed(),
            Ok(false) => {}
            Err(error) => {
                self.message = error;
                return;
            }
        }
        self.stop_idea_preview(true);
        // Track deletion/undo can occur entirely inside the view. Drop stale
        // controller highlights when their instrument track disappears.
        let present: HashSet<_> = self
            .ui
            .project
            .tracks
            .iter()
            .map(|track| track.id)
            .collect();
        self.live_notes
            .held
            .retain(|(track, _, _), _| present.contains(track));
        self.note_routes.values_mut().for_each(|routes| {
            routes
                .iter_mut()
                .for_each(|route| route.retain(|track| present.contains(track)));
        });
        self.note_routes.retain(|_, routes| !routes.is_empty());
        self.sustained.retain(|(track, _)| present.contains(track));
        self.deferred
            .retain(|(track, _, _), _| present.contains(track));
        if let Some(engine) = &self.engine {
            engine.update_project(&self.ui.project, &self.directory);
            engine.metronome(self.metronome);
        }
        self.sync_needed = false;
    }
    fn connect_midi(&mut self, index: Option<usize>, remember: bool) {
        if let Some(engine) = &self.engine {
            engine.panic();
        }
        for take in self.takes.values_mut() {
            let beat = self
                .engine
                .as_ref()
                .map(|e| e.status().position_beats)
                .unwrap_or(take.start);
            take.finish(beat);
        }
        self.midi = None;
        self.midi_selected = None;
        self.sustained.clear();
        self.deferred.clear();
        self.note_routes.clear();
        self.live_notes.held.clear();
        self.last_midi_drops = 0;
        if let Some(index) = index {
            match MidiInputSession::connect(index) {
                Ok(midi) => {
                    self.message = format!(
                        "MIDI connected: {}. Select an instrument track to play; arm it to record.",
                        midi.name
                    );
                    if remember {
                        self.midi_preferences.input_name = Some(midi.name.clone());
                        self.midi_preferences.auto_connect = true;
                    }
                    self.midi = Some(midi);
                    self.midi_selected = Some(index);
                }
                Err(e) => self.message = e,
            }
        } else if remember {
            self.midi_preferences.input_name = None;
            self.midi_preferences.auto_connect = false;
            self.message = "MIDI input disconnected".into();
        }
        if remember {
            let _ = std::fs::write(
                self.config_path("midi-settings.json"),
                serde_json::to_vec_pretty(&self.midi_preferences).unwrap_or_default(),
            );
        }
    }
    fn refresh_midi(&mut self) {
        if self.last_midi_discovery.elapsed() < Duration::from_secs(2) {
            return;
        }
        self.last_midi_discovery = Instant::now();
        let Ok(ports) = midi_io::input_ports() else {
            return;
        };
        if let Some(session) = &self.midi {
            self.midi_selected = ports.iter().position(|port| port.name == session.name);
            if self.midi_selected.is_none() {
                let name = session.name.clone();
                self.connect_midi(None, false);
                self.message =
                    format!("MIDI disconnected: {name}. Reconnect it to resume playing.");
            }
        }
        self.midi_ports = ports;
        if self.midi.is_none()
            && let Some(index) = preferred_midi_port(&self.midi_ports, &self.midi_preferences)
        {
            self.connect_midi(Some(index), false);
        }
    }
    fn load_project(&mut self, path: &Path) {
        self.load_project_with_recovery_choice(path, || {
            const RECOVER: &str = "Recover Autosave";
            const OPEN_SAVED: &str = "Open Saved Version";
            let choice = rfd::MessageDialog::new()
                .set_title("Newer autosave found")
                .set_description("Choose the autosave to recover changes made after the last manual save.")
                .set_buttons(rfd::MessageButtons::YesNoCancelCustom(
                    RECOVER.into(), OPEN_SAVED.into(), "Cancel".into(),
                ))
                .show();
            match choice {
                rfd::MessageDialogResult::Yes => RecoveryChoice::Recover,
                rfd::MessageDialogResult::No => RecoveryChoice::OpenSaved,
                rfd::MessageDialogResult::Custom(button) if button == RECOVER => RecoveryChoice::Recover,
                rfd::MessageDialogResult::Custom(button) if button == OPEN_SAVED => RecoveryChoice::OpenSaved,
                _ => RecoveryChoice::Cancel,
            }
        });
    }

    fn load_project_with_recovery_choice(&mut self, path: &Path, choose: impl FnOnce() -> RecoveryChoice) {
        // Native plugin editors can change the process working directory.
        // Resolve the selected project before loading any instrument/editor.
        let path = if path.is_absolute() {
            path.to_path_buf()
        } else {
            self.runtime_root.join(path)
        };
        match Project::load_with_recovery(&path) {
            Ok((mut project, mut loaded)) => {
                if loaded == path && let Some(recovery) = Project::newer_recovery(&path) {
                    match choose() {
                        RecoveryChoice::Recover => {
                            project = recovery;
                            loaded = Project::recovery_path(&path);
                        }
                        RecoveryChoice::OpenSaved => {}
                        RecoveryChoice::Cancel => return,
                    }
                }
                if let Some(engine) = &self.engine {
                    engine.stop();
                }
                self.stop_idea_preview(false);
                self.close_tempo_detector();
                self.reset_separation();
                self.reset_transcription();
                let directory = path.parent().unwrap_or(Path::new("."));
                let relink = plugins::relink_project(&mut project, directory, &self.plugins);
                let input = self.default_audio_input();
                for track in &mut project.tracks {
                    refresh_noctave_layout(track);
                    if track.kind != TrackKind::Midi && track.audio_input.is_none() {
                        track.audio_input = Some(input);
                    }
                }
                self.analysis_jobs.cancel();
                self.harmony_jobs.cancel();
                self.bass_jobs.cancel();
                self.cancel_mix();
                self.cancel_auto_mix();
                self.cancel_master();
                self.applied_master = None;
                self.applied_mix = None;
                self.rhythm_jobs.cancel();
                self.rhythm_preview_checkpoint = None;
                self.ui.set_rhythm_pending(false);
                self.ui.set_bass_pending(false);
                self.ui.set_harmony_pending(false);
                self.reset_live_notes();
                self.instrument_outputs.clear();
                self.reset_cache_runtime();
                self.directory = directory.to_path_buf();
                self.ui.replace_project(project, Some(path.to_owned()));
                self.ui.dirty = loaded != path || relink.changed();
                self.last_autosave = Instant::now();
                self.playback_start = 0.0;
                self.message = if loaded == path {
                    format!("Opened {}", path.display())
                } else {
                    format!("Recovered project from {}", loaded.display())
                };
                if relink.migrated_sections > 0 {
                    self.message.push_str(&format!(" · Migrated {} instrument(s) to Noctave Orchestra", relink.migrated_sections));
                }
                if relink.replaced > 0 {
                    self.message.push_str(" · Retired Guitar/Bass presets were replaced with sampled defaults");
                }
                self.sync_needed = true;
                if relink.missing > 0 {
                    let message = self.message.clone();
                    self.perform(UiAction::ScanPlugins);
                    self.message = format!("{message} · Searching for missing VST3 plug-ins…");
                }
            }
            Err(e) => self.message = e,
        }
    }
    fn save_now(&mut self, path: PathBuf) {
        if self.promote_session_caches(path.clone()) {
            return;
        }
        self.save_direct(path);
    }
    fn save_direct(&mut self, path: PathBuf) {
        self.stop_idea_preview(false);
        let save_as = self.ui.project_path.as_ref() != Some(&path);
        let result = if save_as {
            self.ui.project.save_as(&path, &self.directory)
        } else {
            self.ui.project.save(&path).map(|_| self.ui.project.clone())
        };
        match result {
            Ok(project) => {
                if save_as {
                    self.ui.preserve_history_sources(&self.directory);
                    self.reset_cache_runtime();
                }
                self.ui.project = project;
                self.directory = path.parent().unwrap_or(Path::new(".")).to_owned();
                self.ui.project_path = Some(path.clone());
                self.ui.dirty = false;
                self.message = format!("Saved {}", path.display());
                self.sync_needed = true;
                if self.close_after_save {
                    self.close_after_save = false;
                    self.begin_close();
                }
                if let Some(action) = self.after_save.take() {
                    self.perform(action);
                }
            }
            Err(e) => {
                if self.close_after_save {
                    self.close_after_save = false;
                    self.close_recovery_error = Some(e.clone());
                }
                self.message = e;
                self.after_save = None;
            }
        }
    }
    fn request_save(&mut self, save_as: bool) {
        if self.cache_runtime.locked() {
            self.message = "Wait for cache maintenance to finish".into();
            return;
        }
        if self.snapshot.is_some() {
            self.message = "Wait for the current instrument state snapshot".into();
            return;
        }
        let path = if !save_as {
            self.ui.project_path.clone()
        } else {
            None
        }
        .or_else(|| {
            self.file_dialog()
                .add_filter("DAW project", &["json"])
                .set_file_name("session.noctave.json")
                .save_file()
        });
        if let Some(path) = path {
            self.stop_recording();
            self.sync();
            if let Some(engine) = &self.engine {
                self.snapshot = Some(SnapshotAction::Save(path));
                engine.request_states();
            } else {
                self.save_now(path);
            }
        } else {
            self.after_save = None;
            self.close_after_save = false;
        }
    }
    fn recovery_document(&self) -> PathBuf {
        self.ui.project_path.clone()
            .unwrap_or_else(|| self.directory.join("session.noctave.json"))
    }

    fn keep_recovery_before_replace(&mut self) -> bool {
        match self.ui.project.save_recovery(self.recovery_document()) {
            Ok(()) => true,
            Err(error) => {
                self.message = format!("Recovery write failed: {error}");
                false
            }
        }
    }

    fn safe_to_replace(&mut self, next: UiAction) -> bool {
        if !self.finish_recording_now() {
            return false;
        }
        if !self.ui.dirty
            && self.takes.is_empty()
            && !self.engine.as_ref().is_some_and(|e| e.status().recording)
        {
            return true;
        }
        let result=rfd::MessageDialog::new().set_title("Unsaved session").set_description("Save this session before replacing it?\nYes: Save · No: Keep recovery and continue · Cancel: Stay here").set_buttons(rfd::MessageButtons::YesNoCancel).show();
        match result {
            rfd::MessageDialogResult::Yes => {
                self.after_save = Some(next);
                self.request_save(false);
                false
            }
            rfd::MessageDialogResult::No => self.keep_recovery_before_replace(),
            _ => false,
        }
    }
    #[cfg(feature = "ui-screenshot")]
    fn begin_recording(&mut self, track_id: Uuid, start: f64, started_at: Instant) {
        if self.engine.is_none() {
            self.message = "Configure an audio device before timed recording".into();
            return;
        }
        if !self.takes.is_empty()
            || self.audio_recording_batch.is_some()
            || self.engine.as_ref().is_some_and(|e| e.status().recording)
        {
            self.message = "Stop the current take first".into();
            return;
        }
        let Some(track) = self.ui.project.find_track(track_id) else {
            return;
        };
        if !track.armed {
            self.message = "Arm the track before recording".into();
            return;
        }
        let kind = track.kind;
        if kind == TrackKind::Midi {
            self.begin_midi_takes(self.midi_recording_targets(), track_id, start, started_at);
        } else {
            let targets = self.audio_recording_targets();
            if targets.is_empty() {
                return;
            }
            if self.saved_loop.is_none() {
                self.saved_loop = self.ui.project.loop_region.take();
            }
            self.sync();
            if let Err(error) = std::fs::create_dir_all(self.directory.join("assets/audio")) {
                self.message = error.to_string();
                self.ui.project.loop_region = self.saved_loop.take();
                self.sync_needed = true;
                return;
            }
            let pending = targets.iter().map(|target| target.track_id).collect();
            match self
                .engine
                .as_ref()
                .unwrap()
                .start_recording_many(targets, start)
            {
                Ok(()) => {
                    self.audio_recording_batch = Some(AudioRecordingBatch {
                        pending,
                        completed: Vec::new(),
                        failures: Vec::new(),
                        recording_offset_ms: self.settings.recording_offset_ms,
                    });
                    self.ui.prepare_audio_recording(track_id);
                    self.message =
                        "Recording armed audio tracks from their own input sources.".into();
                }
                Err(error) => {
                    self.message = error;
                    self.ui.project.loop_region = self.saved_loop.take();
                    self.sync_needed = true;
                }
            }
        }
    }
    fn begin_midi_takes(
        &mut self,
        targets: Vec<Uuid>,
        focus: Uuid,
        start: f64,
        started_at: Instant,
    ) {
        // The take end is not known yet. Protect every locked future clip
        // before starting, rather than allowing a recording to erase it.
        if let Some(locked) = self
            .ui
            .project
            .tracks
            .iter()
            .filter(|track| targets.contains(&track.id))
            .find(|track| {
                track
                    .clips
                    .iter()
                    .any(|clip| clip.locked && clip.end_beat() > start)
            })
        {
            self.message = format!(
                "Unlock future clips in {} before replacement recording",
                locked.name
            );
            return;
        }
        if self.saved_loop.is_none() {
            self.saved_loop = self.ui.project.loop_region.take();
        }
        self.takes = targets
            .iter()
            .map(|&track| {
                (
                    track,
                    MidiTake {
                        track,
                        start,
                        notes: Vec::new(),
                        controls: self.live_midi_controls.get(&track).into_iter().flatten()
                            .copied()
                            .filter(|control| *control != MidiControl::NEUTRAL[control.index()])
                            .map(|control| MidiControlPoint { beat: 0.0, control }).collect(),
                        active: HashMap::new(),
                        positions: HashMap::new(),
                        started_at,
                        original_cache: self
                            .ui
                            .project
                            .find_track_mut(track)
                            .and_then(|track| track.render_cache.take()),
                    },
                )
            })
            .collect();
        // Suppression reaches the worker before unfreezing/loading a track,
        // including when Record is pressed while already playing.
        if let Some(engine) = &self.engine {
            engine.set_midi_recording_tracks(&targets);
        }
        self.sync();
        if let Some(engine) = &self.engine {
            engine.play();
        } else {
            self.takes.clear();
            self.message = "Audio engine required for timed recording".into();
            return;
        }
        self.message = format!(
            "Recording {} armed MIDI tracks in replace mode. Previous clips are silent.",
            targets.len()
        );
        self.ui.prepare_midi_recording(focus);
    }
    fn midi_recording_targets(&self) -> Vec<Uuid> {
        let targets: HashSet<_> = self
            .ui
            .project
            .tracks
            .iter()
            .filter(|track| track.kind == TrackKind::Midi && track.armed)
            .flat_map(|track| {
                external_drums_app::recording_targets_for_track(&self.ui.project, track.id)
            })
            .collect();
        self.ui
            .project
            .tracks
            .iter()
            .filter(|track| targets.contains(&track.id))
            .map(|track| track.id)
            .collect()
    }
    fn default_audio_input(&self) -> AudioInputSource {
        match self.settings.input_processing.channel {
            audio::InputChannel::Mono1 => AudioInputSource::Mono1,
            audio::InputChannel::Mono2 => AudioInputSource::Mono2,
            audio::InputChannel::Stereo => AudioInputSource::Stereo,
        }
    }
    fn audio_recording_targets(&self) -> Vec<audio::AudioRecordTarget> {
        self.ui
            .project
            .tracks
            .iter()
            .filter(|track| track.kind != TrackKind::Midi && track.armed)
            .map(|track| audio::AudioRecordTarget {
                track_id: track.id,
                path: self
                    .directory
                    .join("assets/audio")
                    .join(format!("take-{}.wav", Uuid::new_v4())),
                input_source: track
                    .audio_input
                    .unwrap_or_else(|| self.default_audio_input()),
            })
            .collect()
    }
    fn finish_audio_take(
        &mut self,
        take: Option<FinishedAudioTake>,
        track: Uuid,
        error: Option<String>,
    ) {
        if let Some(batch) = &mut self.audio_recording_batch {
            if !batch.pending.remove(&track) {
                return;
            }
            if let Some(take) = take {
                batch.completed.push(take);
            }
            if let Some(error) = error {
                batch.failures.push(error);
            }
            if !batch.pending.is_empty() {
                return;
            }
            let batch = self.audio_recording_batch.take().unwrap();
            self.commit_audio_takes(batch.completed, batch.failures, batch.recording_offset_ms);
        } else if let Some(take) = take {
            self.commit_audio_takes(
                vec![take],
                error.into_iter().collect(),
                self.settings.recording_offset_ms,
            );
        } else if let Some(error) = error {
            self.message = error;
        }
    }
    fn commit_audio_takes(
        &mut self,
        takes: Vec<FinishedAudioTake>,
        mut failures: Vec<String>,
        recording_offset_ms: f64,
    ) {
        let mut project = self.ui.project.clone();
        let mut captured = 0;
        for take in takes.into_iter().filter(|take| take.frames > 0) {
            let Some(track) = project.find_track(take.track) else {
                failures.push("Recorded track was removed; its audio file is retained.".into());
                continue;
            };
            let role = track.role.clone();
            match project.add_recorded_audio_with_offset(
                take.path,
                take.track,
                take.start,
                role,
                recording_offset_ms,
            ) {
                Ok(_) => captured += 1,
                Err(error) => failures.push(error),
            }
        }
        if captured > 0 {
            self.ui.checkpoint();
            self.ui.project = project;
            self.ui.project_changed();
            self.sync_needed = true;
            self.message =
                format!("Captured {captured} audio tracks; each uses its own input source.");
            if recording_offset_ms != 0.0 {
                self.message.push_str(&format!(
                    " Placement correction {recording_offset_ms:+.1} ms; WAV unchanged."
                ));
            }
        }
        if !failures.is_empty() {
            self.message = failures.join("\n");
        }
    }
    fn stop_recording(&mut self) {
        self.stop_idea_preview(false);
        if let Some(pending) = self.pending_recording.take() {
            self.audio_recording_batch = None;
            if let Some(engine) = &self.engine {
                engine.stop();
            }
            self.restore_recording_caches(pending.original_caches);
        }
        // Loop bypass is a temporary recording transport setting. Restore it
        // before the take's checkpoint so undo removes only the recorded clip.
        if self.saved_loop.is_some() {
            self.ui.project.loop_region = self.saved_loop.take();
            self.sync_needed = true;
        }
        if !self.takes.is_empty() {
            let end = self.position();
            let bpm = self.ui.project.bpm;
            let meter = self.ui.project.time_signature;
            let tempo_map = self.ui.project.tempo_map.clone();
            let mut replacements = Vec::new();
            for mut take in std::mem::take(&mut self.takes).into_values() {
                take.finish(end);
                if let Some(cache) = take.original_cache.take()
                    && let Some(track) = self.ui.project.find_track_mut(take.track)
                    && cache.signature
                        == model::render_signature_with_tempo(track, bpm, meter, &tempo_map)
                {
                    track.render_cache = Some(cache);
                }
                let note_end = take
                    .notes
                    .iter()
                    .map(|note| note.start_beat + note.length_beats)
                    .fold(0.0, f64::max);
                let control_end = take.controls.iter().map(|point| point.beat + 1e-6).fold(0.0, f64::max);
                let length = (end - take.start).max(note_end).max(control_end);
                if length > 0.0 && !take.notes.is_empty() {
                    replacements.push(MidiReplacement {
                        track: take.track,
                        start_beat: take.start,
                        end_beat: take.start + length,
                        notes: take.notes,
                        controls: take.controls,
                    });
                }
            }
            if !replacements.is_empty() {
                let mut committed = self.ui.project.clone();
                match committed.replace_midi_takes(replacements) {
                    Ok(created) => {
                        self.ui.checkpoint();
                        self.ui.project = committed;
                        self.ui.project_changed();
                        let selected = created
                            .iter()
                            .find(|(track, _)| Some(*track) == self.ui.selected_track)
                            .or_else(|| created.first());
                        if let Some((_, clip)) = selected {
                            self.ui.select_clip(*clip);
                        }
                        self.sync_needed = true;
                        self.message = format!(
                            "Captured {} MIDI tracks; replaced previous clips in the take",
                            created.len()
                        );
                    }
                    Err(error) => self.message = error,
                }
            } else {
                self.message = "Recording stopped before a take interval was captured".into();
            }
            // Commit the new arrangement before letting its sequence play.
            self.sync();
            if let Some(engine) = &self.engine {
                engine.set_midi_recording_tracks(&[]);
            }
        }
        if let Some(engine) = &self.engine {
            engine.stop_recording();
        }
    }
    fn finish_recording_now(&mut self) -> bool {
        self.stop_recording();
        self.last_snapshot_error = None;
        if self.sync_needed {
            self.sync();
        }
        if let Some(engine) = &self.engine {
            engine.request_states();
            if let Err(e) = engine.flush() {
                self.message = e;
                return false;
            }
        }
        self.events();
        self.last_snapshot_error.is_none()
    }
    fn advance_audio_restart(&mut self, required: bool) {
        if required && self.audio_restart.is_none() {
            if self
                .audio_restart_last
                .is_none_or(|last| last.elapsed() > Duration::from_secs(10))
            {
                self.audio_restart_attempts = 0;
            }
            self.stop_recording();
            self.reset_live_notes();
            self.pending_editors.clear();
            let barrier = self.engine.as_ref().map(|engine| {
                engine.stop();
                engine.request_states();
                engine.barrier()
            });
            self.audio_restart = Some(CloseRequest {
                started: Instant::now(),
                barrier,
            });
            self.message = "ASIO hardware or clock changed. Finalizing audio…".into();
        }
        if self
            .audio_restart
            .as_ref()
            .is_some_and(CloseRequest::complete)
        {
            // Receive finalized takes/state before dropping the old streams.
            // Poll the barrier once per frame; an unresponsive driver cannot
            // turn every frame into a five-second synchronous flush.
            self.events();
            let had_engine = self.engine.is_some();
            self.loopback_request = None;
            self.engine.take();
            self.asio_panel_device.take();
            self.audio_restart = None;
            if had_engine
                && self.audio_restart_attempts < 2
                && !self.closing
                && self.close_request.is_none()
                && !self.close_prompt
                && !self.close_check_pending
            {
                self.audio_restart_attempts += 1;
                self.audio_restart_last = Some(Instant::now());
                match Engine::new(self.settings.clone()) {
                    Ok(engine) => {
                        engine.set_tuner(self.tuner_settings);
                        self.settings = engine.settings.clone();
                        self.engine = Some(engine);
                        self.audio_error = None;
                        self.sync_needed = true;
                        self.message =
                            "ASIO restarted; input and output channels refreshed.".into();
                        return;
                    }
                    Err(error) => {
                        self.audio_error = Some(error.clone());
                        self.message = error;
                        return;
                    }
                }
            }
            self.message = "ASIO hardware or clock changed. Apply audio settings to restart the driver and refresh its channels.".into();
            self.audio_error = Some(self.message.clone());
        }
    }
    fn note(&mut self, track: Uuid, pitch: u8, velocity: f32, on: bool) {
        self.note_at(track, pitch, velocity, on, None, NoteSource::Ui);
    }
    fn reset_live_notes(&mut self) {
        if let Some(engine) = &self.engine {
            for (&track, controls) in &self.live_midi_controls {
                if controls[MidiControl::Sustain(0).index()] != MidiControl::Sustain(0) {
                    engine.controller(track, 64, 0);
                }
            }
            engine.panic();
        }
        let beat = self.position();
        for take in self.takes.values_mut() {
            take.finish(beat);
        }
        self.live_notes.held.clear();
        self.note_routes.clear();
        self.sustained.clear();
        self.live_midi_controls.clear();
        self.deferred.clear();
    }
    fn release_track_notes(&mut self, track: Uuid) {
        let pitches: Vec<_> = self
            .live_notes
            .pitches()
            .into_iter()
            .filter_map(|(id, pitch)| (id == track).then_some(pitch))
            .collect();
        self.live_notes.held.retain(|(id, _, _), _| *id != track);
        if let Some(engine) = &self.engine {
            if self.live_midi_controls.get(&track).is_some_and(|controls| {
                controls[MidiControl::Sustain(0).index()] != MidiControl::Sustain(0)
            }) {
                engine.controller(track, 64, 0);
            }
            for pitch in pitches {
                engine.note(track, pitch, 0.0, false);
            }
        }
        let beat = self.position();
        for target in external_drums_app::recording_targets_for_track(&self.ui.project, track) {
            if let Some(take) = self.takes.get_mut(&target) {
                take.finish(beat);
            }
        }
        self.note_routes.values_mut().for_each(|routes| {
            routes
                .iter_mut()
                .for_each(|route| route.retain(|id| *id != track));
        });
        self.note_routes.retain(|_, routes| !routes.is_empty());
        self.sustained.retain(|(id, _)| *id != track);
        self.live_midi_controls.remove(&track);
        self.deferred.retain(|(id, _, _), _| *id != track);
    }
    fn instrument_handles_sustain(&self, track: Uuid) -> bool {
        self.ui.project.find_track(track).is_some_and(|track| {
            matches!(track.native_instrument, Some(noctave_lab::synth::NativeInstrument::Synth(_)))
                || track.plugin.as_ref().is_some_and(|plugin| {
                    plugins::is_bundled_instrument(&plugin.name)
                })
        })
    }
    fn note_at(
        &mut self,
        track: Uuid,
        mut pitch: u8,
        velocity: f32,
        on: bool,
        captured_at: Option<Instant>,
        source: NoteSource,
    ) {
        let kit = external_drums_app::shared_kit_for_lane(&self.ui.project, track);
        if source == NoteSource::Ui
            && kit.is_some()
            && let Some(input) = self
                .ui
                .project
                .find_track(track)
                .and_then(|lane| lane.midi_input_note)
        {
            pitch = input;
        }
        if on {
            self.cache_activity();
        }
        if self.ui.project.find_track(track).is_none() || pitch > 127 {
            return;
        }
        let velocity = velocity.clamp(0.0, 1.0);
        let on = on && velocity > 0.0;
        if on {
            self.live_notes.press(track, source, pitch);
        } else if !self.live_notes.release(track, source, pitch) {
            // A stale release or another channel still holding this key must
            // not end its audio voice or the corresponding growing take note.
            return;
        }
        if on
            && self
                .ui
                .project
                .find_track(track)
                .is_none_or(|target| !target.has_instrument())
            && kit.is_none()
        {
            self.message =
                "Load Noctave Synth or a VST3 on this MIDI track to hear its notes".into();
        }
        let sound_track = kit.unwrap_or(track);
        if on
            && self
                .ui
                .project
                .find_track(sound_track)
                .is_some_and(|t| t.render_cache.is_some())
        {
            self.ui.checkpoint();
            if let Some(target) = self.ui.project.find_track_mut(sound_track) {
                target.render_cache = None;
            }
            self.ui.project_changed();
            self.sync();
        }
        // Project/edit commands must reach the worker before live audition in the
        // same frame (new clip, unfreeze, or freshly assigned instrument).
        if self.sync_needed {
            self.sync();
        }
        if let Some(engine) = &self.engine {
            engine.note(track, pitch, velocity, on);
        }
        let beat = self.position();
        let position = self
            .ui
            .active_string_midi_range()
            .and_then(|(id, string, low, high)| {
                (id == track && pitch >= low && pitch <= high).then_some(StringPosition {
                    string,
                    fret: pitch.saturating_sub(low),
                })
            });
        if let Some((target, captured_pitch)) =
            external_drums_app::capture_route(&self.ui.project, track, pitch)
            && let Some(take) = self.takes.get_mut(&target)
            && let Some(beat) = take.beat_at(beat, &self.ui.project, captured_at, Instant::now())
        {
            take.capture_positioned(captured_pitch, velocity, on, beat, position);
        }
    }
    fn route_midi(&mut self) {
        let drops = self.midi.as_ref().map(|m| m.dropped_events()).unwrap_or(0);
        if drops > self.last_midi_drops {
            if let Some(engine) = &self.engine {
                engine.panic();
            }
            self.note_routes.clear();
            self.sustained.clear();
            self.deferred.clear();
            self.live_notes.held.clear();
            let beat = self.position();
            for take in self.takes.values_mut() {
                take.finish(beat);
            }
            self.message =
                "MIDI queue overflow: all notes released; verify the recorded take".into();
        }
        self.last_midi_drops = drops;
        let events = self.midi.as_ref().map(|m| m.drain()).unwrap_or_default();
        self.route_midi_events(events);
    }
    fn route_midi_events(&mut self, events: Vec<midi_io::MidiEvent>) {
        // Only rigs explicitly armed in Forge's Live page listen here.
        // Audio tracks and buses can use a foot controller without arming
        // an instrument or consuming its note/pedal stream.
        let mut forge_changed = false;
        for event in &events {
            if let MidiMessage::ControlChange { channel, controller, value } = event.message {
                let route = |effects: &mut [noctave_lab::effects::AudioEffect]| {
                    let mut changed = false;
                    for fx in effects {
                        if fx.enabled && let noctave_lab::effects::EffectSettings::Forge { patch, files } = &mut fx.settings {
                            changed |= noctave_forge::live_control(fx.id.as_u128(), patch, files, channel, controller, value);
                        }
                    }
                    changed
                };
                for track in &mut self.ui.project.tracks {
                    if route(&mut track.effects) {
                        track.render_cache = None;
                        forge_changed = true;
                    }
                }
                for bus in &mut self.ui.project.routing.buses { forge_changed |= route(&mut bus.effects); }
                forge_changed |= route(&mut self.ui.project.master_effects);
            }
        }
        if forge_changed { self.ui.project_changed(); self.sync_needed = true; }
        if !events.is_empty() {
            self.stop_accompaniment_before_live_audition();
        }
        self.sync_string_midi_focus();
        let mut targets: Vec<Uuid> = self
            .ui
            .project
            .tracks
            .iter()
            .filter(|t| t.kind == TrackKind::Midi && t.armed)
            .map(|t| t.id)
            .collect();
        if targets.is_empty()
            && let Some(id) = self.ui.selected_track
            && self
                .ui
                .project
                .find_track(id)
                .is_some_and(|t| t.kind == TrackKind::Midi)
        {
            targets.push(id);
        }
        targets.retain(|id| self.string_midi_target(*id, None));
        if let Some((id, _, _, _)) = self.ui.active_string_midi_range()
            && !targets.contains(&id)
        {
            targets.push(id);
        }
        // The rack source fans notes and controllers out to its owned pads.
        // Arming both levels must not deliver the same strike twice or create
        // duplicate MIDI takes. Existing note-off routes remain remembered.
        let source_targets = targets.clone();
        targets.retain(|id| {
            let Some(pad) = self
                .ui
                .project
                .find_track(*id)
                .and_then(|track| track.external_drum_pad.as_ref())
            else {
                return true;
            };
            if !source_targets.contains(&pad.source_track) {
                return true;
            }
            let Some(source) = self.ui.project.find_track(pad.source_track) else {
                return true;
            };
            !crate::external_drums_app::rack_source_covers_pad(&self.ui.project, source, *id)
        });
        for event in events {
            let destinations = match event.message {
                MidiMessage::NoteOn { channel, pitch, .. } => {
                    let targets: Vec<_> = targets
                        .iter()
                        .copied()
                        .filter(|id| self.string_midi_target(*id, Some(pitch)))
                        .filter(|id| {
                            self.ui.project.find_track(*id).is_some_and(|track| {
                                track.midi_input_note.is_none_or(|note| note == pitch)
                            })
                        })
                        .collect();
                    self.note_routes
                        .entry((channel, pitch))
                        .or_default()
                        .push(targets.clone());
                    targets.clone()
                }
                MidiMessage::NoteOff { channel, pitch } => {
                    self.consume_midi_note_routes(channel, pitch)
                }
                MidiMessage::PitchBend { channel, .. } | MidiMessage::ControlChange {
                    channel,
                    controller: 1 | 64 | 120 | 123,
                    ..
                } => {
                    let mut all = targets.clone();
                    all.extend(
                        self.sustained
                            .iter()
                            .filter(|(_, ch)| *ch == channel)
                            .map(|(track, _)| *track),
                    );
                    all.extend(
                        self.note_routes
                            .iter()
                            .filter(|((ch, _), _)| *ch == channel)
                            .flat_map(|(_, routes)| routes.iter().flatten().copied()),
                    );
                    all.extend(
                        self.live_notes
                            .held
                            .keys()
                            .filter_map(|(track, source, _)| {
                                (*source == NoteSource::Midi(channel)).then_some(*track)
                            }),
                    );
                    all.sort();
                    all.dedup();
                    all
                }
                _ => targets.clone(),
            };
            for track in destinations {
                match event.message {
                    MidiMessage::NoteOn {
                        channel,
                        pitch,
                        velocity,
                    } => {
                        let source = NoteSource::Midi(channel);
                        if let Some(count) = self.deferred.remove(&(track, channel, pitch)) {
                            for _ in 0..count {
                                self.note_at(
                                    track,
                                    pitch,
                                    0.0,
                                    false,
                                    Some(event.received_at),
                                    source,
                                );
                            }
                        }
                        self.note_at(
                            track,
                            pitch,
                            velocity,
                            true,
                            Some(event.received_at),
                            source,
                        );
                    }
                    MidiMessage::NoteOff { channel, pitch } => {
                        if self.sustained.contains(&(track, channel)) && !self.instrument_handles_sustain(track) {
                            *self.deferred.entry((track, channel, pitch)).or_default() += 1;
                        } else {
                            self.note_at(
                                track,
                                pitch,
                                0.0,
                                false,
                                Some(event.received_at),
                                NoteSource::Midi(channel),
                            );
                        }
                    }
                    MidiMessage::ControlChange {
                        channel,
                        controller: 64,
                        value,
                    } => {
                        let direct_pedal = self.instrument_handles_sustain(track);
                        if direct_pedal {
                            self.capture_midi_control(track, MidiControl::Sustain(value), event.received_at);
                            if let Some(engine) = &self.engine {
                                engine.controller(track, 64, value);
                            }
                        }
                        if value >= 64 || direct_pedal && value > 0 {
                            self.sustained.insert((track, channel));
                        } else {
                            self.sustained.remove(&(track, channel));
                            let released: Vec<_> = self
                                .deferred
                                .keys()
                                .filter(|(id, ch, _)| *id == track && *ch == channel)
                                .copied()
                                .collect();
                            for (id, ch, pitch) in released {
                                let count = self.deferred.remove(&(id, ch, pitch)).unwrap_or(0);
                                for _ in 0..count {
                                    self.note_at(
                                        id,
                                        pitch,
                                        0.0,
                                        false,
                                        Some(event.received_at),
                                        NoteSource::Midi(ch),
                                    );
                                }
                            }
                        }
                    }
                    MidiMessage::ControlChange {
                        channel,
                        controller: controller @ (120 | 123),
                        value,
                    } => {
                        let pitches = self.live_notes.release_channel(track, channel);
                        for pitch in pitches {
                            if let Some(engine) = &self.engine {
                                engine.note(track, pitch, 0.0, false);
                            }
                            let beat = self.position();
                            if let Some((target, captured_pitch)) =
                                external_drums_app::capture_route(&self.ui.project, track, pitch)
                                && let Some(take) = self.takes.get_mut(&target)
                                && let Some(beat) = take.beat_at(
                                    beat,
                                    &self.ui.project,
                                    Some(event.received_at),
                                    Instant::now(),
                                )
                            {
                                take.capture(captured_pitch, 0.0, false, beat);
                            }
                        }
                        self.deferred
                            .retain(|(id, ch, _), _| *id != track || *ch != channel);
                        self.sustained.remove(&(track, channel));
                        if self.instrument_handles_sustain(track) {
                            self.capture_midi_control(track, MidiControl::Sustain(0), event.received_at);
                            if let Some(engine) = &self.engine {
                                engine.controller(track, 64, 0);
                            }
                        }
                        // A shared kit receives one global controller, including
                        // when the destination is an individual MIDI lane. Keep
                        // voices held by sibling lanes or other input sources.
                        if !self.has_held_instrument_voice(track)
                            && let Some(engine) = &self.engine
                        {
                            engine.controller(track, controller, value);
                        }
                    }
                    MidiMessage::ControlChange {
                        controller, value, ..
                    } => {
                        if controller == 1 {
                            self.capture_midi_control(track, MidiControl::Modulation(value), event.received_at);
                        }
                        if let Some(engine) = &self.engine {
                            engine.controller(track, controller, value);
                        }
                    }
                    MidiMessage::PitchBend { value, .. } => {
                        let value = (i32::from(value) + 8192).clamp(0, 16383) as u16;
                        self.capture_midi_control(track, MidiControl::PitchBend(value), event.received_at);
                        if let Some(engine) = &self.engine {
                            engine.pitch_bend(track, value);
                        }
                    }
                    MidiMessage::ProgramChange { .. } => {
                        self.message="MIDI program changes are not applied automatically; use instrument parameters/state.".into();
                    }
                }
            }
            if let MidiMessage::ControlChange {
                channel,
                controller: 120 | 123,
                ..
            } = event.message
            {
                self.note_routes.retain(|(ch, _), _| *ch != channel);
            }
            self.note_routes.retain(|_, routes| !routes.is_empty());
        }
    }
    fn capture_midi_control(&mut self, track: Uuid, control: MidiControl, received_at: Instant) {
        let track = external_drums_app::shared_kit_for_lane(&self.ui.project, track).unwrap_or(track);
        let live = self.live_midi_controls.entry(track).or_insert(MidiControl::NEUTRAL);
        let previous = std::mem::replace(&mut live[control.index()], control);
        if previous == control {
            return;
        }
        let current = self.position();
        if let Some(take) = self.takes.get_mut(&track)
            && let Some(beat) = take.beat_at(current, &self.ui.project, Some(received_at), Instant::now())
        {
            take.controls.push(MidiControlPoint { beat: (beat - take.start).max(0.0), control });
        }
    }
    fn export(&mut self, path: PathBuf, format: export::ExportFormat) {
        self.export_with_options(
            path,
            export::ExportKind::Mix,
            export::ExportOptions {
                quality: self.ui.export_quality(),
                sample_rate: self.settings.sample_rate,
                format,
                selection: None,
            },
        );
    }

    fn export_with_options(
        &mut self,
        path: PathBuf,
        kind: export::ExportKind,
        options: export::ExportOptions,
    ) {
        if self.export_running {
            self.message = "An export is already running".into();
            return;
        }
        let project = self.ui.project.clone();
        let dir = self.directory.clone();
        let (tx, rx) = mpsc::channel();
        self.jobs.push(rx);
        self.export_running = true;
        self.message = format!("Rendering {:?} export · {:?}…", kind, options.quality);
        let cancelled = Arc::new(AtomicBool::new(false));
        self.export_cancellation = Some(cancelled.clone());
        self.render_cancellations.push(cancelled.clone());
        let (progress_tx, progress_rx) = mpsc::channel();
        self.export_progress = Some(progress_rx);
        std::thread::spawn(move || {
            let result = noctave_lab::export_worker::export_in_process_worker(
                project, &dir, &path, kind, options, &cancelled,
                |phase| { let _ = progress_tx.send(phase); },
            );
            let _ = tx.send(JobResult::Export(result));
        });
    }
    fn selected_idea_analysis(&self) -> Option<UiAnalysis> {
        let track = self.ui.selected_track?;
        let source = idea_source(&self.ui.project, track, self.ui.selected_clip_id())?;
        let result = valid_idea_analysis(&self.ui.project, source.id)?;
        Some(UiAnalysis {
            track,
            notes: result.notes.clone(),
            confidence: result.confidence,
            warnings: result.warnings.clone(),
        })
    }
    /// Restores current editorial state, never a stale pre-preview project copy.
    /// Return the original position for an immediately following recording action.
    fn stop_idea_preview(&mut self, resume: bool) -> Option<f64> {
        self.clear_tempo_preview_state();
        self.reference_jobs.cancel();
        self.ui.reference_comparison = None;
        let preview = self.idea_preview.take()?;
        self.ui.set_accompaniment_previewing(false);
        if preview.harmony {
            self.ui.set_harmony_previewing(false);
        }
        if preview.bass {
            self.ui.set_bass_previewing(false);
        }
        if preview.rhythm {
            self.ui.set_rhythm_previewing(false);
        }
        if preview.mix {
            self.ui.set_mix_previewing(false);
        }
        if preview.auto_mix {
            self.ui.set_auto_mix_previewing(false);
        }
        if preview.master {
            self.ui.set_master_previewing(false);
        }
        if let Some(engine) = &self.engine {
            engine.stop_native_preview();
            engine.pause();
            engine.update_project(&self.ui.project, &self.directory);
            engine.metronome(self.metronome);
            engine.seek(preview.position);
            if resume && preview.playing {
                engine.play();
            }
        }
        Some(preview.position)
    }
    fn finish_idea_preview(&mut self, request: Uuid) -> bool {
        if !self
            .idea_preview
            .is_some_and(|preview| preview.request == request)
        {
            return false;
        }
        self.stop_idea_preview(true);
        true
    }
    fn preview_idea(&mut self, source: Uuid, mode: IdeaPreviewMode, target: Option<Uuid>) {
        if self.pending_recording.is_some()
            || self.audio_recording_batch.is_some()
            || !self.takes.is_empty()
            || self
                .engine
                .as_ref()
                .is_some_and(|engine| engine.status().recording)
        {
            self.message = "End the current take before auditioning an idea".into();
            return;
        }
        let project = match idea_preview_project(&self.ui.project, source, mode, target) {
            Ok(project) => project,
            Err(error) => {
                self.message = error;
                return;
            }
        };
        let source_clip = self.ui.project.find_clip(source).unwrap().clone();
        let previous = self.idea_preview;
        let position = previous.map_or_else(|| self.position(), |preview| preview.position);
        let playing = previous.map_or_else(
            || {
                self.engine
                    .as_ref()
                    .is_some_and(|engine| engine.status().playing)
            },
            |preview| preview.playing,
        );
        self.stop_idea_preview(false);
        self.reset_live_notes();
        let Some(engine) = &self.engine else {
            self.message = "Open Audio settings to enable phrase audition".into();
            return;
        };
        let request = Uuid::new_v4();
        match engine.preview(
            request,
            &project,
            &self.directory,
            source_clip.start_beat,
            source_clip.end_beat(),
        ) {
            Ok(()) => {
                self.idea_preview = Some(IdeaPreviewSession {
                    request,
                    source,
                    mode,
                    position,
                    playing,
                    harmony: false,
                    bass: false,
                    rhythm: false,
                    mix: false,
                    auto_mix: false,
                    master: false,
                });
                self.sync_needed = false;
                self.message =
                    "Auditioning the source phrase; the arrangement stays unchanged".into();
            }
            Err(error) => self.message = error,
        }
    }
    fn store_idea_analysis(
        &mut self,
        project: Uuid,
        track: Uuid,
        source: Uuid,
        signature: String,
        result: analysis::AnalysisResult,
    ) -> bool {
        let Some(owner) = idea_owner(&self.ui.project, source).filter(|owner| owner.id == track)
        else {
            return false;
        };
        let role = owner.role.clone().unwrap_or_else(|| "melody".into());
        let clip = self.ui.project.find_clip(source).unwrap();
        if self.ui.project.id != project
            || ideas::source_signature(&self.ui.project, clip, &role) != signature
        {
            self.message = "Source changed during analysis; analyze the layer again".into();
            return false;
        }
        let span = clip.length_beats;
        let old = self.ui.project.raw_idea(source);
        let settings = old.map(|idea| idea.settings.clone()).unwrap_or_default();
        if settings.locked {
            self.message = "Idea locked during analysis; previous interpretation preserved".into();
            return false;
        }
        let previous = old
            .and_then(|idea| idea.analysis.as_ref())
            .map(|analysis| analysis.notes.as_slice());
        let baseline = previous.or(Some(result.notes.as_slice()));
        let interpreted =
            match ideas::interpret_notes(&result.notes, baseline, &role, &settings, span) {
                Ok(result) => result,
                Err(error) => {
                    self.message = error;
                    return false;
                }
            };
        let mut warnings = result.warnings;
        for warning in interpreted.warnings {
            if !warnings.contains(&warning) {
                warnings.push(warning);
            }
        }
        let count = interpreted.notes.len();
        let analysis = IdeaAnalysis {
            signature,
            detector_version: ideas::DETECTOR_VERSION,
            source_length_beats: span,
            role,
            raw_notes: result.notes,
            notes: interpreted.notes,
            observations: result.observations,
            phrases: result.phrases,
            confidence: result.confidence,
            warnings,
        };
        let mut candidate = old.cloned().unwrap_or_else(|| ideas::RawIdea::new(source));
        candidate.analysis = Some(analysis.clone());
        if let Err(error) = candidate.validate() {
            self.message = error;
            return false;
        }
        self.stop_idea_preview(true);
        self.ui.checkpoint();
        self.ui.project.ensure_raw_idea(source).analysis = Some(analysis);
        self.ui.project_changed();
        self.sync_needed = true;
        self.message =
            format!("Detected {count} notes. Review the interpretation before applying it.");
        true
    }
    fn reinterpret_idea(&mut self, source: Uuid) {
        let Some(idea) = self.ui.project.raw_idea(source).cloned() else {
            return;
        };
        if idea.settings.locked {
            self.message = "Unlock this idea before changing its interpretation".into();
            return;
        }
        let Some(mut analysis) = valid_idea_analysis(&self.ui.project, source).cloned() else {
            self.message = "Source changed; analyze the layer again".into();
            return;
        };
        let interpreted = match ideas::interpret_notes(
            &analysis.raw_notes,
            Some(&analysis.notes),
            &analysis.role,
            &idea.settings,
            analysis.source_length_beats,
        ) {
            Ok(result) => result,
            Err(error) => {
                self.message = error;
                return;
            }
        };
        analysis.notes = interpreted.notes;
        // These messages describe the current interpretation, not acoustic
        // evidence. Replace them when its musical settings change.
        analysis.warnings.retain(|warning| {
            !warning.starts_with("Pretty ") && !warning.starts_with("Loose uses ")
        });
        for warning in interpreted.warnings {
            if !analysis.warnings.contains(&warning) {
                analysis.warnings.push(warning);
            }
        }
        if idea.analysis.as_ref() == Some(&analysis) {
            return;
        }
        let mut candidate = idea;
        candidate.analysis = Some(analysis.clone());
        if let Err(error) = candidate.validate() {
            self.message = error;
            return;
        }
        self.stop_idea_preview(true);
        // The settings gesture already owns the undo checkpoint in DawUi.
        self.ui.project.raw_idea_mut(source).unwrap().analysis = Some(analysis);
        self.ui.project_changed();
        self.sync_needed = true;
        self.message =
            "Updated the cached interpretation; original audio and applied MIDI are preserved"
                .into();
    }
    fn analyze_idea(&mut self, track: Uuid) {
        if self.rhythm_jobs.pending() {
            self.message = "Finish or cancel the rhythm operation before pitch analysis".into();
            return;
        }
        if self.analysis_jobs.pending() {
            return;
        }
        let Some(source_track) = self.ui.project.find_track(track) else {
            return;
        };
        let source = idea_source(&self.ui.project, track, self.ui.selected_clip_id());
        let Some(source) = source else {
            self.message = "Record or import a WAV on this idea layer first".into();
            return;
        };
        if self
            .ui
            .project
            .raw_idea(source.id)
            .is_some_and(|idea| idea.settings.locked)
        {
            self.message = "Unlock this idea before re-analyzing it".into();
            return;
        }
        let ClipContent::Audio { path, .. } = &source.content else {
            return;
        };
        let path = if Path::new(path).is_absolute() {
            PathBuf::from(path)
        } else {
            self.directory.join(path)
        };
        let role = source_track.role.clone().unwrap_or_else(|| "melody".into());
        let bpm = self.ui.project.bpm;
        let project = self.ui.project.id;
        let timing = self.ui.project.tempo_timeline();
        let signature = ideas::source_signature(&self.ui.project, &source, &role);
        let (tx, rx) = mpsc::channel();
        self.jobs.push(rx);
        let (request, cancelled) = self.analysis_jobs.start();
        self.message = "Analyzing single-note pitch locally…".into();
        std::thread::spawn(move || {
            let result = (|| {
                if cancelled.load(Ordering::Relaxed) {
                    return Err("Pitch analysis cancelled".into());
                }
                let mut wave = model::load_wave(path)?;
                if cancelled.load(Ordering::Relaxed) {
                    return Err("Pitch analysis cancelled".into());
                }
                let first = (source.source_offset_beats * 60.0 / bpm * wave.sample_rate as f64)
                    .floor() as usize;
                let count = (timing
                    .seconds_between(source.start_beat, source.start_beat + source.length_beats)
                    * wave.sample_rate as f64)
                    .ceil() as usize;
                if first >= wave.samples.len() {
                    return Err("Clip source offset is beyond the recording".into());
                }
                wave.samples =
                    wave.samples[first..(first + count).min(wave.samples.len())].to_vec();
                let mut result =
                    analysis::analyze_reference_with_cancel(&wave, bpm, &role, &cancelled)?;
                for note in &mut result.notes {
                    let start =
                        timing.advance_beats(source.start_beat, note.start_beat * 60.0 / bpm);
                    let end = timing.advance_beats(
                        source.start_beat,
                        (note.start_beat + note.length_beats) * 60.0 / bpm,
                    );
                    note.start_beat = start - source.start_beat;
                    note.length_beats = end - start;
                }
                for phrase in &mut result.phrases {
                    phrase.start_beat = timing
                        .advance_beats(source.start_beat, phrase.start_beat * 60.0 / bpm)
                        - source.start_beat;
                    phrase.end_beat = timing
                        .advance_beats(source.start_beat, phrase.end_beat * 60.0 / bpm)
                        - source.start_beat;
                    phrase.start_beat = phrase.start_beat.clamp(0.0, source.length_beats);
                    phrase.end_beat = phrase.end_beat.clamp(0.0, source.length_beats);
                }
                result
                    .phrases
                    .retain(|phrase| phrase.end_beat > phrase.start_beat);
                let mut retained_notes = Vec::new();
                let mut retained_observations = Vec::new();
                for (mut note, observation) in result.notes.into_iter().zip(result.observations) {
                    let end = (note.start_beat + note.length_beats).min(source.length_beats);
                    note.start_beat = note.start_beat.clamp(0.0, source.length_beats);
                    note.length_beats = end - note.start_beat;
                    if note.length_beats > 0.0 {
                        retained_notes.push(note);
                        retained_observations.push(observation);
                    }
                }
                result.notes = retained_notes;
                result.observations = retained_observations;
                Ok(result)
            })();
            let _ = tx.send(JobResult::Analysis {
                request,
                project,
                track,
                source: source.id,
                signature,
                result,
            });
        });
    }
    fn request_freeze(&mut self, track: Uuid, region: Option<cache_app::RegionJobMeta>) {
        if region.is_some() && self.ui.project.routing.has_instrument_outputs(track) {
            self.message = "Use Freeze Track to cache all assigned instrument outputs together.".into();
            return;
        }
        if !self.takes.is_empty()
            || self
                .engine
                .as_ref()
                .is_some_and(|engine| engine.status().recording)
        {
            self.message = "End the current take before freezing an instrument".into();
            return;
        }
        if self.snapshot.is_some()
            || self.cache_runtime.maintenance
            || !self.freezing.is_empty()
        {
            self.message = "Wait for the current state snapshot or cache worker".into();
            return;
        }
        self.sync();
        if let Some(engine) = &self.engine {
            self.snapshot = Some(SnapshotAction::Freeze(track, region));
            self.pending_editors.remove(&track);
            engine.close_editor(track);
            self.cache_runtime.open_editors.remove(&track);
            if self.ui.project.routing.has_instrument_outputs(track) {
                engine.request_instrument_state(track);
            } else {
                engine.request_states();
            }
        } else {
            self.start_cache_render_region(track, region, false);
        }
    }
    fn apply_loopback_measurement(
        &mut self,
        request: Uuid,
        result: Result<noctave_lab::recording_timing::LoopbackMeasurement, String>,
    ) {
        let Some((active, route)) = &self.loopback_request else { return };
        if *active != request { return; }
        let current = &self.settings;
        let same_stream = route.backend == current.backend && route.input_device == current.input_device
            && route.output_device == current.output_device && route.input_pair == current.input_pair
            && route.output_pair == current.output_pair && route.sample_rate == current.sample_rate
            && route.buffer_size == current.buffer_size && route.raw_input == current.raw_input
            && route.low_latency == current.low_latency && route.playback_buffer_periods == current.playback_buffer_periods;
        self.loopback_request = None;
        if !same_stream { return; }
        match result {
            Ok(measurement) => {
                if let Err(error) =
                    noctave_lab::recording_timing::validate_offset(measurement.recommended_offset_ms)
                {
                    self.message = error.clone();
                    self.loopback_result = Some(Err(error));
                    return;
                }
                self.settings.recording_offset_ms = measurement.recommended_offset_ms;
                match std::fs::write(
                    self.config_path("audio-settings.json"),
                    serde_json::to_vec_pretty(&self.settings).unwrap_or_default(),
                ) {
                    Ok(()) => {
                        self.message = format!(
                            "Loopback calibrated: RT {:.1} ms, Offset {:+.1} ms ({}, corr {:.2})",
                            measurement.total_round_trip_ms,
                            measurement.recommended_offset_ms,
                            measurement.channel_label,
                            measurement.peak_correlation
                        );
                    }
                    Err(error) => {
                        self.message = format!(
                            "Loopback calibrated for this session; cannot save settings: {error}"
                        );
                    }
                }
                self.loopback_result = Some(Ok(measurement));
            }
            Err(error) => {
                self.message = error.clone();
                self.loopback_result = Some(Err(error));
            }
        }
    }
    fn spawn_reference_analysis(&mut self, path: PathBuf, for_master: bool, clip: Option<(String, f64, f64)>) {
        if self.ui.reference_pending_flag {
            self.ui.reference_message_text =
                "Wait for the current reference analysis to finish".into();
            return;
        }
        let project = self.ui.project.id;
        let (tx, rx) = mpsc::channel();
        self.jobs.push(rx);
        self.ui.reference_pending_flag = true;
        self.ui.reference_message_text = format!(
            "Analyzing reference '{}'...",
            path.file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| "audio".into())
        );
        std::thread::spawn(move || {
            let result = match clip {
                Some((name, offset, duration)) => mix_assistant::analyze_reference_clip(&path, name, offset, duration),
                None => mix_assistant::analyze_reference_file(&path),
            };
            let _ = tx.send(JobResult::ReferenceAnalyzed {
                project,
                for_master,
                result,
            });
        });
    }
    fn load_reference_track(&mut self, for_master: bool) {
        if self.ui.reference_pending_flag {
            self.ui.reference_message_text =
                "Wait for the current reference analysis to finish".into();
            return;
        }
        if let Some(path) = self
            .file_dialog()
            .add_filter("Audio reference", &["wav", "mp3", "flac", "ogg", "m4a"])
            .pick_file()
        {
            self.spawn_reference_analysis(path, for_master, None);
        }
    }
    fn analyze_clip_as_reference(&mut self, clip_id: Uuid, for_master: bool) {
        let Some(clip) = self.ui.project.find_clip(clip_id) else {
            self.ui.reference_message_text = "Selected audio clip no longer exists".into();
            return;
        };
        let model::ClipContent::Audio { path, .. } = &clip.content else {
            self.ui.reference_message_text = "Reference analysis requires an audio clip".into();
            return;
        };
        let resolved = model::Project::resolve_audio_path(path, &self.directory);
        let offset = clip.source_offset_beats * 60.0 / self.ui.project.bpm;
        let duration = self.ui.project.seconds_between(clip.start_beat, clip.end_beat());
        self.spawn_reference_analysis(resolved, for_master, Some((clip.name.clone(), offset, duration)));
    }
    fn clear_reference_track(&mut self, for_master: bool) {
        self.ui.checkpoint();
        if for_master {
            self.ui.project.master_settings.reference = None;
            self.stop_master_preview();
        } else {
            self.ui.project.auto_mix_settings.reference = None;
            self.stop_auto_mix_preview();
        }
        self.ui.project_changed();
        self.sync_needed = true;
        self.ui.reference_message_text = "Reference track cleared".into();
    }
    fn finish_reference_analysis(
        &mut self,
        project: Uuid,
        for_master: bool,
        result: Result<mix_assistant::ReferenceProfile, String>,
    ) {
        self.ui.reference_pending_flag = false;
        if project != self.ui.project.id {
            return;
        }
        match result {
            Ok(profile) => {
                self.ui.checkpoint();
                let lufs = profile
                    .metrics
                    .loudness_lufs
                    .map_or("--".into(), |value| format!("{value:.1} LUFS"));
                let summary = format!(
                    "Loaded reference '{}' ({lufs}, {:.0}% width)",
                    profile.name,
                    profile.metrics.stereo_width * 100.0
                );
                if for_master {
                    self.ui.project.master_settings.reference = Some(profile);
                    self.stop_master_preview();
                } else {
                    self.ui.project.auto_mix_settings.reference = Some(profile);
                    self.stop_auto_mix_preview();
                }
                self.ui.project_changed();
                self.sync_needed = true;
                self.ui.reference_message_text = summary.clone();
                self.message = summary;
            }
            Err(error) => {
                self.ui.reference_message_text = error.clone();
                self.message = error;
            }
        }
    }
    fn assign_instrument(&mut self, track: Uuid, plugin: model::PluginRef) {
        self.release_track_notes(track);
        self.instrument_outputs.remove(&track);
        let identity = (plugin.path.clone(), plugin.class_id.clone());
        if self.ui.project.find_track(track).and_then(|track| track.plugin.as_ref())
            .is_none_or(|previous| previous.path != identity.0 || previous.class_id != identity.1)
        {
            self.ui.project.routing.disconnect_instrument_outputs(track);
        }
        for candidate in &mut self.ui.project.tracks {
            if candidate.kind == TrackKind::Midi && candidate.id != track {
                candidate.armed = false;
            }
        }
        if let Some(target) = self.ui.project.find_track_mut(track) {
            if let Some(engine) = &self.engine {
                engine.retry_failed_instrument(track);
            }
            target.plugin = Some(plugin);
            target.native_instrument = None;
            target.string_layout = None;
            refresh_noctave_layout(target);
            target.render_cache = None;
            target.armed = true;
            target.monitor = true;
            target.muted = false;
            self.ui.project_changed();
            self.ui.prepare_instrument_track(track);
            self.pending_editors.insert(track, identity);
            self.sync_needed = true;
            self.parameters.clear();
            self.parameter_track = None;
            self.message = "Loading instrument in background…".into();
        }
    }
    fn assign_idea_preview_instrument(&mut self, idea: Uuid, plugin: model::PluginRef) {
        if self
            .ui
            .project
            .find_track(idea)
            .is_none_or(|track| track.kind != TrackKind::Idea)
        {
            return;
        }
        let matches_plugin = |track: &model::Track| {
            track.kind == TrackKind::Midi
                && track.has_pitched_instrument()
                && track.plugin.as_ref().is_some_and(|saved| {
                    saved.path == plugin.path && saved.class_id == plugin.class_id
                })
        };
        // Repeated drops select the already loaded sound, including its current
        // preset. They must not allocate another sampler or reset its state.
        let existing = self
            .ui
            .idea_preview_instrument_target(idea)
            .and_then(|id| self.ui.project.find_track(id))
            .filter(|track| matches_plugin(track))
            .map(|track| track.id);
        if let Some(track) = existing {
            self.ui.prepare_idea_preview_instrument(idea, track);
            self.message = "Preview instrument selected. Open preview instrument to choose its sound, then use B · Interpreted MIDI after Analyze take.".into();
            return;
        }
        self.ui.checkpoint();
        let track = self
            .ui
            .idea_preview_instrument_target(idea)
            .unwrap_or_else(|| self.ui.project.add_track(TrackKind::Midi));
        let name = plugin.name.clone();
        self.assign_instrument(track, plugin);
        if let Some(target) = self.ui.project.find_track_mut(track) {
            target.name = format!("Idea preview · {name}");
            target.armed = false;
            target.monitor = false;
        }
        self.ui.register_idea_preview_instrument(idea, track);
        self.ui.prepare_idea_preview_instrument(idea, track);
        self.message = "Loading Raw Idea preview instrument. Choose its sound, then Analyze take and use B · Interpreted MIDI; Apply sends the result to Arrange.".into();
    }
    fn instrument_failed(&mut self, track_id: Uuid, path: String, class_id: String, error: String) {
        let Some(track) = self.ui.project.find_track(track_id) else {
            return;
        };
        if !track
            .plugin
            .as_ref()
            .is_some_and(|plugin| plugin.path == path && plugin.class_id == class_id)
        {
            return;
        }
        let name = track.name.clone();
        if self
            .pending_editors
            .get(&track_id)
            .is_some_and(|identity| identity == &(path, class_id))
        {
            self.pending_editors.remove(&track_id);
        }
        self.message = format!("{name}: {error}");
    }
    fn assign_native_instrument(
        &mut self,
        track: Option<Uuid>,
        instrument: noctave_lab::synth::NativeInstrument,
    ) {
        if let Err(error) = instrument.validate() {
            self.message = error;
            return;
        }
        if track.is_some_and(|id| {
            self.ui
                .project
                .find_track(id)
                .is_none_or(|t| t.kind != TrackKind::Midi)
        }) {
            self.message = format!("{} needs a MIDI track", instrument.name());
            return;
        }
        let name = instrument.name();
        let drums = matches!(instrument, noctave_lab::synth::NativeInstrument::Drums(_));
        self.ui.checkpoint();
        let id = track.unwrap_or_else(|| {
            let id = self.ui.project.add_track(TrackKind::Midi);
            let target = self.ui.project.find_track_mut(id).unwrap();
            target.name = name.into();
            if matches!(instrument, noctave_lab::synth::NativeInstrument::Drums(_)) {
                target.role = Some("drums".into());
            }
            id
        });
        self.release_track_notes(id);
        self.instrument_outputs.remove(&id);
        self.ui.project.routing.disconnect_instrument_outputs(id);
        self.pending_editors.remove(&id);
        for candidate in &mut self.ui.project.tracks {
            if candidate.kind == TrackKind::Midi && candidate.id != id {
                candidate.armed = false;
            }
        }
        let target = self.ui.project.find_track_mut(id).unwrap();
        target.plugin = None;
        target.native_instrument = Some(instrument);
        target.render_cache = None;
        target.string_layout = None;
        target.armed = true;
        target.monitor = true;
        target.muted = false;
        if drums {
            self.ui.project.rhythm_settings.target = Some(id);
        }
        self.ui.project_changed();
        self.ui.prepare_instrument_track(id);
        self.parameters.clear();
        self.parameter_track = None;
        self.sync_needed = true;
        self.message = format!("{name} ready · play MIDI or its instrument pads");
    }

    fn poll_library_render(&mut self,ctx:&egui::Context){
        let Some((project,rx))=&self.library_render else{return};
        let result=match rx.try_recv(){
            Ok(result)=>result,
            Err(std::sync::mpsc::TryRecvError::Empty)=>{ctx.request_repaint_after(Duration::from_millis(30));return}
            Err(_)=>Err("Preview worker stopped".into())
        };
        let valid=*project==self.ui.project.id;
        self.library_render=None;
        if !valid || self.idea_preview.is_some() || self.pending_recording.is_some(){return}
        let Some(engine)=&self.engine else{return};
        let status=engine.status();
        if status.recording||status.playing{return}
        let request=Uuid::new_v4();
        match result.and_then(|playback|engine.preview_samples(request,playback)){
            Ok(())=>{
                self.idea_preview=Some(IdeaPreviewSession{request,source:self.ui.project.id,
                    mode:IdeaPreviewMode::Interpreted,position:status.position_beats,playing:false,
                    harmony:false,bass:false,rhythm:false,mix:false,auto_mix:false,master:false});
                self.message="Auditioning preset".into();
            }
            Err(e)=>{self.ui.status_toast=e.clone();self.message=e;}
        }
    }
    fn perform(&mut self, action: UiAction) {
        if matches!(&action,UiAction::PreviewLibrary(_)) &&
            (self.pending_recording.is_some() || self.engine.as_ref().is_some_and(|e|e.status().recording||e.status().playing)) {
            self.ui.status_toast="Stop transport before auditioning".into();
            return;
        }
        if matches!(&action,UiAction::Play|UiAction::Stop|UiAction::Pause|UiAction::LoadNativeSynth{..}|UiAction::LoadNativeDrums{..}|UiAction::AddInstrumentTrack{..}|UiAction::LoadPlugin{..}){
            self.library_render=None;
        }
        match &action {
            UiAction::DetectTempo { clip } => {
                self.detect_clip_tempo(*clip);
                return;
            }
            UiAction::PreviewDetectedTempo => {
                self.preview_detected_tempo();
                return;
            }
            UiAction::StopTempoPreview => {
                self.stop_tempo_preview();
                return;
            }
            UiAction::ApplyDetectedTempo => {
                self.apply_detected_tempo();
                return;
            }
            UiAction::CloseTempoDetector => {
                self.close_tempo_detector();
                return;
            }
            UiAction::GuitarTones(action) => {
                self.manage_guitar_tones(action);
                return;
            }
            UiAction::CompareReference { for_master } => {
                self.compare_reference(*for_master);
                return;
            }
            UiAction::StopReferenceComparison => {
                if self.ui.reference_comparison.is_some() {
                    self.stop_idea_preview(true);
                }
                return;
            }
            UiAction::SaveSignatureTone { track } => {
                self.save_guitar_tone(*track);
                return;
            }
            UiAction::PreviewChordMap { chords } => {
                if !self.takes.is_empty()
                    || self.pending_recording.is_some()
                    || self.audio_recording_batch.is_some()
                    || self.export_running
                {
                    self.message = "Finish recording or export before hearing Chord Map".into();
                } else {
                    self.stop_accompaniment_before_live_audition();
                    if let Some(engine) = &self.engine {
                        if let Err(error) = engine.audition_chord_map_path(chords) {
                            self.message = error;
                        }
                    } else {
                        self.message = "Open Audio settings to hear Chord Map".into();
                    }
                }
                return;
            }
            UiAction::StopChordMap => {
                if let Some(engine) = &self.engine {
                    engine.stop_chord_map_audition();
                }
                return;
            }
            _ => {}
        }
        // Tuning is an input diagnostic: opening or changing it must not stop
        // an audition, move transport, invalidate caches, or alter a project.
        if let UiAction::SetTunerSettings(settings) = &action {
            self.set_tuner_settings(*settings);
            return;
        }
        if matches!(
            &action,
            UiAction::AuditionNote { .. }
                | UiAction::NoteOn { .. }
                | UiAction::NoteOff { .. }
                | UiAction::AuditionExternalDrumPad { .. }
        ) {
            self.stop_accompaniment_before_live_audition();
        }
        self.cache_activity();
        if !matches!(
            &action,
            UiAction::PreviewRhythm { .. } | UiAction::StopRhythmPreview | UiAction::CancelRhythm
        ) {
            let resume = matches!(
                &action,
                UiAction::ProjectChanged
                    | UiAction::AddGuitarDiTrack { .. }
                    | UiAction::RecallSignatureTone { .. }
                    | UiAction::ApplyMetalcoreTone { .. }
                    | UiAction::GenerateRhythm
                    | UiAction::ApplyRhythm { .. }
                    | UiAction::AnalyzeRhythm
                    | UiAction::CalibrateDrums { .. }
            );
            self.cancel_pending_rhythm_preview(resume);
        }
        match &action {
            UiAction::PreviewIdea { .. }
            | UiAction::StopIdeaPreview
            | UiAction::PreviewHarmony { .. }
            | UiAction::StopHarmonyPreview
            | UiAction::PreviewMix { .. }
            | UiAction::StopMixPreview
            | UiAction::GenerateAutoMix
            | UiAction::CancelAutoMix
            | UiAction::PreviewAutoMix { .. }
            | UiAction::StopAutoMixPreview
            | UiAction::AnalyzeMix
            | UiAction::CancelMix
            | UiAction::AnalyzeMaster
            | UiAction::GenerateAutoMaster
            | UiAction::CancelMaster
            | UiAction::PreviewMaster { .. }
            | UiAction::StopMasterPreview
            | UiAction::PreviewBass { .. }
            | UiAction::StopBassPreview
            | UiAction::AnalyzeRhythm
            | UiAction::CalibrateDrums { .. }
            | UiAction::GenerateRhythm
            | UiAction::CancelRhythm
            | UiAction::PreviewRhythm { .. }
            | UiAction::StopRhythmPreview
            | UiAction::GenerateBass
            | UiAction::CancelBass
            | UiAction::GenerateHarmony
            | UiAction::GenerateAccompaniment { .. }
            | UiAction::CancelAccompaniment
            | UiAction::PreviewAccompaniment
            | UiAction::CancelHarmony
            | UiAction::AnalyzeIdeaStack
            | UiAction::StartRecording { .. }
            | UiAction::AnalyzeIdea { .. }
            | UiAction::CancelAnalysis
            | UiAction::AuditionNote { .. }
            | UiAction::NoteOn { .. }
            | UiAction::NoteOff { .. } => {}
            UiAction::AuditionExternalDrumPad { .. } => {}
            UiAction::ProjectChanged
            | UiAction::AddGuitarDiTrack { .. }
            | UiAction::RecallSignatureTone { .. }
            | UiAction::ApplyMetalcoreTone { .. }
            | UiAction::ReinterpretIdea { .. }
            | UiAction::ApplyHarmony { .. }
            | UiAction::ApplyAccompaniment
            | UiAction::ApplyAutoMix { .. }
            | UiAction::ApplyMix { .. }
            | UiAction::ResetMix
            | UiAction::ApplyMaster { .. }
            | UiAction::ApplyAutoMaster { .. }
            | UiAction::ResetMaster
            | UiAction::ApplyBass { .. }
            | UiAction::ApplyRhythm { .. }
            | UiAction::DuplicateSection { .. }
            | UiAction::ApplyIdeaInterpretation { .. } => {
                self.stop_idea_preview(true);
            }
            _ => {
                self.stop_idea_preview(false);
            }
        }
        match action {
            UiAction::PreviewLibrary(sound)=>{
                if self.library_render.is_some(){self.ui.status_toast="Preparing previous preview…".into();return;}
                let Some(engine)=&self.engine else{self.ui.status_toast="Open Audio settings to preview".into();return};
                if engine.status().recording||engine.status().playing||self.pending_recording.is_some(){
                    self.ui.status_toast="Stop transport before auditioning".into();return;
                }
                let descriptor=match sound.as_ref(){
                    noctave_lab::audition::Sound::Program{class_id,..}=>self.plugins.iter().find(|p|p.class_id==*class_id).cloned(),
                    _=>None
                };
                let rate=self.settings.sample_rate;
                let(tx,rx)=std::sync::mpsc::channel();
                self.library_render=Some((self.ui.project.id,rx));
                std::thread::spawn(move||{let _=tx.send(noctave_lab::audition::render(*sound,descriptor,rate));});
                self.message="Preparing preset preview…".into();
            }
            UiAction::Play => {
                if self.pending_recording.is_some() {
                    self.stop_recording();
                }
                if self.sync_needed {
                    self.sync();
                }
                if let Some(engine) = &self.engine {
                    engine.seek(self.playback_start);
                    engine.play();
                } else {
                    self.message = "Open Audio settings to enable playback".into();
                }
            }
            UiAction::Pause => {
                self.stop_recording();
                self.reset_live_notes();
                if let Some(engine) = &self.engine {
                    engine.pause();
                }
            }
            UiAction::Stop => {
                self.stop_recording();
                if let Some(engine) = &self.engine {
                    engine.stop();
                    engine.seek(self.playback_start);
                }
                self.sustained.clear();
                self.deferred.clear();
                self.note_routes.clear();
                self.live_notes.held.clear();
            }
            UiAction::Seek(beat) => {
                if let Some(engine) = &self.engine {
                    if !engine.status().recording
                        && self.takes.is_empty()
                        && self.pending_recording.is_none()
                    {
                        engine.seek(beat);
                    } else {
                        self.message = "Stop recording before moving the playhead".into();
                    }
                }
            }
            UiAction::StartRecording { track } => {
                if let Some(position) = self.stop_idea_preview(false) {
                    self.queue_recording_from(track, Some(position));
                } else {
                    self.queue_recording(track);
                }
            }
            UiAction::SetPlaybackStart(beat) => {
                if beat.is_finite()
                    && beat >= 0.0
                    && self.takes.is_empty()
                    && self.pending_recording.is_none()
                    && !self
                        .engine
                        .as_ref()
                        .is_some_and(|engine| engine.status().recording)
                {
                    self.playback_start = beat;
                    self.reset_live_notes();
                    if let Some(engine) = &self.engine {
                        engine.seek(beat);
                    }
                } else {
                    self.message = "Stop recording before choosing a playback start".into();
                }
            }
            UiAction::StopRecording => self.stop_recording(),
            UiAction::ProjectChanged => {
                self.sync_needed = true;
                if self
                    .applied_master
                    .as_ref()
                    .is_some_and(|applied| applied.restored(&self.ui.project))
                {
                    self.applied_master = None;
                    self.ui.set_master_applied(false);
                }
                if self
                    .applied_mix
                    .as_ref()
                    .is_some_and(|applied| applied.restored(&self.ui.project))
                {
                    self.applied_mix = None;
                    self.ui.set_mix_applied(false);
                }
            }
            UiAction::Save => self.request_save(false),
            UiAction::SaveAs => self.request_save(true),
            UiAction::New => {
                if self.safe_to_replace(UiAction::New) {
                    self.close_tempo_detector();
                    self.reset_separation();
                    self.reset_transcription();
                    self.analysis_jobs.cancel();
                    self.harmony_jobs.cancel();
                    self.bass_jobs.cancel();
                    self.cancel_mix();
                    self.cancel_auto_mix();
                    self.cancel_master();
                    self.applied_master = None;
                    self.applied_mix = None;
                    self.rhythm_jobs.cancel();
                    self.rhythm_preview_checkpoint = None;
                    self.ui.set_rhythm_pending(false);
                    self.ui.set_bass_pending(false);
                    self.ui.set_harmony_pending(false);
                    self.reset_live_notes();
                    if let Some(engine) = &self.engine {
                        engine.stop();
                    }
                    self.reset_cache_runtime();
                    self.directory = self
                        .runtime_root
                        .join("sessions")
                        .join(Uuid::new_v4().to_string());
                    let _ = std::fs::create_dir_all(self.directory.join("assets/audio"));
                    self.ui.replace_project(Project::new(), None);
                    self.playback_start = 0.0;
                    self.sync_needed = true;
                }
            }
            UiAction::Open => {
                if self.safe_to_replace(UiAction::Open)
                    && let Some(path) = self
                        .file_dialog()
                        .add_filter("DAW project / recovery", &["json", "recovery", "bak"])
                        .pick_file()
                {
                    self.load_project(&path);
                }
            }
            UiAction::ImportAudio | UiAction::ImportAudioAt { .. } => {
                if let Some(path) = self
                    .file_dialog()
                    .add_filter("Audio (WAV, MP3)", &["wav", "mp3"])
                    .pick_file()
                {
                    match action {
                        UiAction::ImportAudioAt { track, beat } => {
                            self.import_audio_path_at(&path, Some(track), beat);
                        }
                        _ => self.import_audio_path(&path),
                    }
                }
            }
            UiAction::ChooseSeparationAudio => self.choose_separation_audio(),
            UiAction::StartSeparation {
                source_clip,
                labels,
                stereo_positions,
            } => {
                if self.transcription.view.status.busy() {
                    self.message =
                        "Finish or cancel MIDI conversion before separating audio".into();
                } else {
                    self.start_separation(source_clip, labels, stereo_positions);
                }
            }
            UiAction::CancelSeparation => self.cancel_separation(),
            UiAction::ResumeSeparation => {
                if self.transcription.view.status.busy() {
                    self.message =
                        "Finish or cancel MIDI conversion before separating audio".into();
                } else {
                    self.resume_separation();
                }
            }
            UiAction::ImportSeparationResults => self.import_separation_results(),
            UiAction::ApplySeparationResults { mute_source } => {
                self.apply_separation_results(mute_source)
            }
            UiAction::ChooseTranscriptionAudio => self.choose_transcription_audio(),
            UiAction::StartTranscription { source_clip, role } => {
                self.start_transcription(source_clip, role)
            }
            UiAction::CancelTranscription => self.cancel_transcription(),
            UiAction::ResumeTranscription => self.resume_transcription(),
            UiAction::ApplyTranscription => self.apply_transcription(),
            UiAction::ImportMidi | UiAction::ImportMidiAt { .. } => {
                if let Some(path) = self
                    .file_dialog()
                    .add_filter("Standard MIDI", &["mid", "midi"])
                    .pick_file()
                {
                    let warnings = midi_io::import_file(&path)
                        .map(|i| i.warnings.join("; "))
                        .unwrap_or_default();
                    let (target, beat) = match action {
                        UiAction::ImportMidiAt { track, beat } => (track, beat),
                        _ => (None, self.position()),
                    };
                    let mut project = self.ui.project.clone();
                    let imported = match target {
                        Some(track) => project.import_midi_into(&path, track, beat).map(|_| Some(track)),
                        None => project.import_midi(&path, beat).map(|ids| ids.first().copied()),
                    };
                    match imported {
                        Ok(first) => {
                            self.ui.checkpoint();
                            self.ui.project = project;
                            if let Some(id) = first {
                                self.ui.select_track(id);
                                self.ui.reveal_selected_track();
                            }
                            self.ui.project_changed();
                            self.sync_needed = true;
                            self.message =
                                format!("MIDI notes imported; session tempo retained. {warnings}");
                        }
                        Err(e) => self.message = e,
                    }
                }
            }
            UiAction::ExportMidi => {
                if let Some(path) = self
                    .file_dialog()
                    .add_filter("MIDI", &["mid"])
                    .set_file_name("song.mid")
                    .save_file()
                {
                    self.message = match self.ui.project.export_midi(&path) {
                        Ok(()) => format!("MIDI exported to {}", path.display()),
                        Err(e) => e,
                    };
                }
            }
            UiAction::ExportWav | UiAction::ExportFlac => {
                if self.mix_busy() || self.mix_jobs.pending() {
                    self.message =
                        "Wait for the current render or instrument state snapshot".into();
                    return;
                }
                let format = if matches!(action, UiAction::ExportFlac) {
                    export::ExportFormat::Flac
                } else {
                    export::ExportFormat::Wav
                };
                let (filter_name, default_name) = match format {
                    export::ExportFormat::Wav => ("WAV", "song.wav"),
                    export::ExportFormat::Flac => ("FLAC", "song.flac"),
                };
                if let Some(path) = self
                    .file_dialog()
                    .add_filter(filter_name, &[format.extension()])
                    .set_file_name(default_name)
                    .save_file()
                {
                    self.stop_recording();
                    self.sync();
                    if let Some(engine) = &self.engine {
                        self.snapshot = Some(SnapshotAction::Export(path, format));
                        self.message = "Reading plug-in state for export…".into();
                        engine.request_states();
                    } else {
                        self.export(path, format);
                    }
                }
            }
            UiAction::ExportSelection { selection, format } => {
                if self.mix_busy() || self.mix_jobs.pending() {
                    self.message = "Finish recording or the active render before exporting".into();
                    return;
                }
                let extension = format.extension();
                if let Some(path) = self.file_dialog()
                    .add_filter(format.label(), &[extension])
                    .set_file_name(format!("selection.{extension}"))
                    .save_file()
                {
                    self.sync();
                    let kind = export::ExportKind::Mix;
                    let options = export::ExportOptions {
                        quality: self.ui.export_quality(),
                        sample_rate: self.settings.sample_rate,
                        format,
                        selection: Some(selection),
                    };
                    if let Some(engine) = &self.engine {
                        self.snapshot = Some(SnapshotAction::ExportBundle(path, kind, options));
                        self.message = "Reading plug-in state for export…".into();
                        engine.request_states();
                    } else {
                        self.export_with_options(path, kind, options);
                    }
                }
            }
            UiAction::FitAudioTempo { clip, target_beats, markers } => {
                self.fit_audio_tempo(clip, target_beats, markers);
            }
            UiAction::SnapWarpMarker { clip, marker } => self.snap_warp_marker(clip, marker),
            UiAction::CancelAudioTempoFit => self.cancel_audio_tempo_fit(),
            UiAction::BounceAudioClip { clip } => self.request_clip_bounce(clip),
            UiAction::ExportStems | UiAction::ExportGeneratedParts => {
                if self.mix_busy() || self.mix_jobs.pending() || self.master_jobs.pending() {
                    self.message = "Finish recording or the active render before exporting".into();
                    return;
                }
                let kind = if matches!(action, UiAction::ExportGeneratedParts) {
                    export::ExportKind::GeneratedParts
                } else {
                    export::ExportKind::Stems
                };
                if let Some(parent) = self.file_dialog().pick_folder() {
                    let label = if kind == export::ExportKind::GeneratedParts {
                        "generated-parts"
                    } else {
                        "stems"
                    };
                    let path = parent.join(format!("{label}-{}", Uuid::new_v4()));
                    let options = export::ExportOptions {
                        quality: self.ui.export_quality(),
                        sample_rate: self.settings.sample_rate,
                        format: self.ui.export_format(),
                        selection: None,
                    };
                    self.sync();
                    if let Some(engine) = &self.engine {
                        self.snapshot = Some(SnapshotAction::ExportBundle(path, kind, options));
                        self.message = "Reading plug-in state for export…".into();
                        engine.request_states();
                    } else {
                        self.export_with_options(path, kind, options);
                    }
                }
            }
            UiAction::CancelExport => {
                if let Some(cancelled) = &self.export_cancellation {
                    cancelled.store(true, Ordering::Relaxed);
                    self.message = "Stopping the render worker…".into();
                } else if matches!(
                    self.snapshot,
                    Some(SnapshotAction::Export(_, _) | SnapshotAction::ExportBundle(_, _, _) | SnapshotAction::Bounce { .. })
                ) {
                    self.snapshot = Some(SnapshotAction::CancelledMix);
                    self.message = "Export cancelled before rendering".into();
                }
            }
            UiAction::ScanPlugins => {
                if self.scan_running {
                    return;
                }
                self.scan_running = true;
                self.message =
                    "Scanning VST3 folders; legacy factories are probed in child processes…".into();
                let (tx, rx) = mpsc::channel();
                self.jobs.push(rx);
                std::thread::spawn(move || {
                    let report =
                        plugins::scan_plugins_with_report(&plugins::default_search_paths());
                    let _ = tx.send(JobResult::Scan(report));
                });
            }
            UiAction::LoadPlugin { track, plugin } => {
                self.ui.checkpoint();
                self.assign_instrument(track, plugin);
            }
            UiAction::AddInstrumentTrack { plugin } => {
                self.ui.checkpoint();
                let track = self.ui.project.add_track(TrackKind::Midi);
                self.assign_instrument(track, plugin);
            }
            UiAction::AddIdeaPreviewInstrument { idea, plugin } => {
                self.assign_idea_preview_instrument(idea, plugin);
            }
            UiAction::LoadNativeSynth { track, settings } => {
                self.assign_native_instrument(
                    track,
                    noctave_lab::synth::NativeInstrument::Synth(settings),
                );
            }
            UiAction::LoadNativeDrums { track, settings } => {
                self.assign_native_instrument(
                    track,
                    noctave_lab::synth::NativeInstrument::Drums(settings),
                );
            }
            UiAction::AuditionDrum {
                track,
                note,
                velocity,
            } => {
                if !velocity.is_finite()
                    || noctave_lab::drums::DrumPiece::from_midi(note).is_none()
                    || !self.ui.project.find_track(track).is_some_and(|t| {
                        matches!(
                            t.native_instrument,
                            Some(noctave_lab::synth::NativeInstrument::Drums(_))
                        )
                    })
                {
                    return;
                }
                // A pad sends a paired hit; drums preserve their natural decay
                // after note-off, and UI keys/takes never retain a held note.
                self.note(track, note, velocity, true);
                self.note(track, note, 0.0, false);
            }
            UiAction::ImportDrumPreset { track } => {
                if !self.ui.project.find_track(track).is_some_and(|t| {
                    matches!(
                        t.native_instrument,
                        Some(noctave_lab::synth::NativeInstrument::Drums(_))
                    )
                }) {
                    return;
                }
                if let Some(path) = self
                    .file_dialog()
                    .add_filter("Noctave Drums preset", &["json"])
                    .pick_file()
                {
                    match noctave_lab::drums::load_preset(&path) {
                        Ok(settings) => {
                            self.ui.checkpoint();
                            let target = self.ui.project.find_track_mut(track).unwrap();
                            target.native_instrument =
                                Some(noctave_lab::synth::NativeInstrument::Drums(settings.into()));
                            target.render_cache = None;
                            self.ui.project_changed();
                            self.sync_needed = true;
                            self.message = "Drum preset imported".into();
                        }
                        Err(error) => self.message = format!("Cannot import drum preset: {error}"),
                    }
                }
            }
            UiAction::ExportDrumPreset { track } => {
                if let Some(noctave_lab::synth::NativeInstrument::Drums(settings)) = self
                    .ui
                    .project
                    .find_track(track)
                    .and_then(|t| t.native_instrument.clone())
                    && let Some(path) = self
                        .file_dialog()
                        .add_filter("Noctave Drums preset", &["json"])
                        .set_file_name("drum-preset.json")
                        .save_file()
                {
                    self.message = match noctave_lab::drums::save_preset(&settings, &path) {
                        Ok(()) => format!("Drum preset saved to {}", path.display()),
                        Err(error) => error,
                    };
                }
            }
            UiAction::ImportSynthPreset { track } => {
                if !self.ui.project.find_track(track).is_some_and(|t| {
                    matches!(
                        t.native_instrument,
                        Some(noctave_lab::synth::NativeInstrument::Synth(_))
                    )
                }) {
                    return;
                }
                if let Some(path) = self
                    .file_dialog()
                    .add_filter("Noctave Synth preset", &["json"])
                    .pick_file()
                {
                    let result = noctave_lab::synth::load_preset(&path);
                    match result {
                        Ok(settings) => {
                            self.ui.checkpoint();
                            let target = self.ui.project.find_track_mut(track).unwrap();
                            target.native_instrument =
                                Some(noctave_lab::synth::NativeInstrument::Synth(settings));
                            target.render_cache = None;
                            self.ui.project_changed();
                            self.sync_needed = true;
                            self.message = "Synth preset imported".into();
                        }
                        Err(error) => self.message = format!("Cannot import synth preset: {error}"),
                    }
                }
            }
            UiAction::ExportSynthPreset { track } => {
                if let Some(noctave_lab::synth::NativeInstrument::Synth(settings)) = self
                    .ui
                    .project
                    .find_track(track)
                    .and_then(|t| t.native_instrument.clone())
                    && let Some(path) = self
                        .file_dialog()
                        .add_filter("Noctave Synth preset", &["json"])
                        .set_file_name("synth-preset.json")
                        .save_file()
                {
                    self.message = match noctave_lab::synth::save_preset(&settings, &path) {
                        Ok(()) => format!("Synth preset saved to {}", path.display()),
                        Err(error) => error,
                    };
                }
            }
            UiAction::UnloadPlugin { track } => {
                self.instrument_outputs.remove(&track);
                self.release_track_notes(track);
                self.pending_editors.remove(&track);
                self.ui.checkpoint();
                self.ui.project.routing.disconnect_instrument_outputs(track);
                if let Some(target) = self.ui.project.find_track_mut(track) {
                    target.plugin = None;
                    target.native_instrument = None;
                    target.string_layout = None;
                    target.render_cache = None;
                    self.ui.project_changed();
                    self.sync_needed = true;
                    self.parameters.clear();
                }
            }
            UiAction::SetParameter { track, id, value } => {
                self.set_instrument_parameter(track, id, value);
            }
            UiAction::RouteInstrumentOutput { source, bus, name } => {
                let mut candidate = self.ui.project.clone();
                match noctave_lab::routing::route_instrument_output(&mut candidate, source, bus, name.as_deref()) {
                    Ok(()) => {
                        self.ui.checkpoint();
                        self.ui.project = candidate;
                        self.ui.project_changed();
                        self.sync_needed = true;
                        self.message = "Updated VST3 instrument output routing".into();
                    }
                    Err(error) => self.message = error,
                }
            }
            UiAction::SetHostRelease { track, settings } => {
                if settings.validate().is_err()
                    || self.ui.project.find_track(track).is_none_or(|t| t.plugin.is_none())
                {
                    return;
                }
                if self.ui.project.find_track(track).is_some_and(|t| t.host_release != settings) {
                    let invalidate_cache = self.ui.project.find_track(track)
                        .is_some_and(|t| !t.host_release.is_bypassed() || !settings.is_bypassed());
                    self.ui.checkpoint();
                    if let Some(target) = self.ui.project.find_track_mut(track) {
                        target.host_release = settings;
                        if invalidate_cache {
                            target.render_cache = None;
                        }
                    }
                    if !settings.is_bypassed() {
                        self.ui.project.version = self.ui.project.version.max(noctave_lab::model::HOST_INSTRUMENT_PROJECT_VERSION);
                    }
                    self.ui.project_changed();
                }
                self.sync_needed = true;
                self.message = if settings.is_bypassed() {
                    "DAW note hold bypassed · the instrument receives normal note-offs".into()
                } else {
                    format!("DAW note hold · {:.0} ms after key release", settings.hold_ms)
                };
            }
            UiAction::LoadEffectPlugin {
                target,
                plugin,
                index,
            } => {
                self.load_effect_plugin(target, plugin, index);
            }
            UiAction::RecallSignatureTone { track } => {
                match noctave_lab::guitar_tones::load_signature(&self.signature_tone_path) {
                    Ok(chain) => self.apply_guitar_tone(track, chain),
                    Err(error) => self.message = error,
                }
            }
            UiAction::ApplyMetalcoreTone { track } => {
                self.apply_guitar_tone(track, noctave_lab::guitar_tones::metalcore_di());
            }
            UiAction::AddGuitarDiTrack { input } => self.add_guitar_di_track(input),
            UiAction::OpenEffectEditor { target, effect } => {
                self.open_effect_editor(noctave_lab::routing::EffectTarget {
                    node: target,
                    effect,
                });
            }
            UiAction::AutomateVstParameter { target, parameter, beat } => {
                self.automate_vst_parameter(target, parameter, beat);
            }
            UiAction::SetEffectParameter {
                target,
                effect,
                id,
                value,
            } => {
                self.set_effect_parameter(
                    noctave_lab::routing::EffectTarget {
                        node: target,
                        effect,
                    },
                    id,
                    value,
                );
            }
            UiAction::CreateExternalDrumRack { track } => {
                self.request_drum_rack(track, external_drums_app::DrumRackOperation::Create)
            }
            UiAction::AddExternalDrumPad { rack, note } => {
                self.request_drum_rack(rack, external_drums_app::DrumRackOperation::Add(note))
            }
            UiAction::RebuildExternalDrumRack { rack } => {
                self.request_drum_rack(rack, external_drums_app::DrumRackOperation::Rebuild)
            }
            UiAction::ApplyExternalDrumPreset { rack, preset } => {
                self.request_drum_rack(rack, external_drums_app::DrumRackOperation::Preset(preset))
            }
            UiAction::AuditionExternalDrumPad {
                rack,
                note,
                velocity,
            } => self.audition_drum_pad(rack, note, velocity),
            UiAction::OpenPluginEditor { mut track } => {
                if let Some(owner) = self
                    .ui
                    .project
                    .find_track(track)
                    .and_then(|lane| lane.external_drum_pad)
                    && let Some(root) = self.ui.project.find_track(owner.source_track)
                    && root
                        .external_drum_rack
                        .as_ref()
                        .is_some_and(|rack| rack.enabled && rack.shared_instance)
                    && external_drums_app::rack_source_covers_pad(&self.ui.project, root, track)
                {
                    track = root.id;
                }
                if self
                    .ui
                    .project
                    .find_track(track)
                    .is_some_and(|target| target.native_instrument.is_some())
                {
                    self.ui.prepare_instrument_track(track);
                    return;
                }
                if self.freezing.contains(&track)
                    || matches!(&self.snapshot, Some(SnapshotAction::Freeze(id, _)) if *id == track)
                {
                    self.message =
                        "Finish the track render before opening its instrument editor".into();
                    return;
                }
                if self
                    .ui
                    .project
                    .find_track(track)
                    .is_some_and(|t| t.render_cache.is_some() || !t.region_caches.is_empty())
                {
                    self.ui.checkpoint();
                    if let Some(target) = self.ui.project.find_track_mut(track) {
                        target.render_cache = None;
                        target.region_caches.clear();
                    }
                    self.ui.project_changed();
                    self.sync();
                }
                if self.sync_needed {
                    self.sync();
                }
                if let Some(engine) = &self.engine {
                    engine.open_editor(track);
                    self.cache_runtime.open_editors.insert(track);
                }
            }
            UiAction::Metronome(on) => {
                self.metronome = on;
                if let Some(engine) = &self.engine {
                    engine.metronome(on);
                }
            }
            UiAction::BrowseAudioBackend(backend) => {
                match audio::device_names_for_backend(backend) {
                    Ok((inputs, outputs)) => {
                        self.audio_browser_backend = backend;
                        self.inputs = inputs;
                        self.outputs = outputs;
                    }
                    Err(error) => self.message = error,
                }
            }
            UiAction::OpenAudioControlPanel => {
                if self.opening_audio.is_some() {
                    self.message = "Audio devices are still opening.".into();
                    return;
                }
                if self.settings.backend != AudioBackend::Asio || !self.finish_recording_now() {
                    return;
                }
                self.reset_live_notes();
                let device = self
                    .engine
                    .as_ref()
                    .map(Engine::control_panel_device)
                    .or_else(|| self.asio_panel_device.clone())
                    .map(Ok)
                    .unwrap_or_else(|| audio::asio_control_device(&self.settings.output_device));
                self.loopback_request = None;
            self.engine.take();
                match device {
                    Ok(device) => match noctave_lab::asio_audio::open_control_panel(&device) {
                        Ok(()) => {
                            self.asio_panel_device = Some(device);
                            self.message = "Select the DS-ORCA / HD USB input and output in ASIO4ALL. Close its panel, then Apply audio settings.".into();
                            self.audio_error = Some(self.message.clone());
                        }
                        Err(error) => {
                            self.audio_error = Some(error.clone());
                            self.message = error;
                        }
                    },
                    Err(error) => {
                        self.audio_error = Some(error.clone());
                        self.message = error;
                    }
                }
            }
            UiAction::ConfigureAudio {
                backend,
                raw_input,
                low_latency,
                input_pair,
                output_pair,
                input_device,
                output_device,
                sample_rate,
                buffer_size,
                playback_buffer_periods,
            } => {
                if self.audio_restart.is_some() || self.opening_audio.is_some() {
                    self.message =
                        "Finalizing the previous ASIO stream; Apply again when it stops.".into();
                    return;
                }
                if !self.finish_recording_now() {
                    return;
                }
                self.reset_live_notes();
                self.loopback_request = None;
            self.engine.take();
                self.asio_panel_device.take();
                self.audio_restart_attempts = 0;
                self.audio_restart_last = None;
                let preserve_offset = self.settings.backend == backend
                    && self.settings.raw_input == raw_input
                    && self.settings.low_latency == low_latency
                    && self.settings.input_pair == input_pair
                    && self.settings.output_pair == output_pair
                    && self.settings.input_device == input_device
                    && self.settings.output_device == output_device
                    && self.settings.sample_rate == sample_rate
                    && self.settings.buffer_size == buffer_size;
                let offset_was_set = self.settings.recording_offset_ms != 0.0;
                self.settings = AudioSettings {
                    backend,
                    raw_input,
                    low_latency,
                    input_pair,
                    output_pair,
                    input_device,
                    output_device,
                    sample_rate,
                    buffer_size,
                    playback_buffer_periods,
                    auto_low_latency_recording: self.settings.auto_low_latency_recording,
                    recording_offset_ms: if preserve_offset {
                        self.settings.recording_offset_ms
                    } else {
                        0.0
                    },
                    input_processing: self.settings.input_processing,
                };
                match Engine::new(self.settings.clone()) {
                    Ok(engine) => {
                        engine.set_tuner(self.tuner_settings);
                        self.audio_error = None;
                        self.settings = engine.settings.clone();
                        self.engine = Some(engine);
                        self.message = format!(
                            "{} configured · {} Hz",
                            backend.label(),
                            self.settings.sample_rate
                        );
                        if offset_was_set && !preserve_offset {
                            self.message.push_str(" · Recording offset reset for changed device settings; recheck loopback timing.");
                        }
                        let _ = std::fs::write(
                            self.config_path("audio-settings.json"),
                            serde_json::to_vec_pretty(&self.settings).unwrap_or_default(),
                        );
                        self.sync_needed = true;
                    }
                    Err(e) => {
                        self.audio_error = Some(e.clone());
                        self.message = e;
                    }
                }
                self.audio_browser_backend = backend;
                let (inputs, outputs) =
                    audio::device_names_for_backend(backend).unwrap_or_default();
                self.inputs = inputs;
                self.outputs = outputs;
            }
            UiAction::SetInputProcessing(settings) => {
                self.settings.input_processing = settings.sanitized();
                if let Some(engine) = &self.engine {
                    engine.set_input_processing(self.settings.input_processing);
                }
                if let Err(error) = std::fs::write(
                    self.config_path("audio-settings.json"),
                    serde_json::to_vec_pretty(&self.settings).unwrap_or_default(),
                ) {
                    self.message = format!("Input changed; settings could not be saved: {error}");
                }
            }
            UiAction::SetAutoLowLatencyRecording(enabled) => {
                if self.pending_recording.is_some()
                    || self.audio_recording_batch.is_some()
                    || !self.takes.is_empty()
                    || self
                        .engine
                        .as_ref()
                        .is_some_and(|engine| engine.status().recording)
                {
                    self.message =
                        "Finish recording before changing automatic recording mode".into();
                    return;
                }
                self.settings.auto_low_latency_recording = enabled;
                if let Some(engine) = &mut self.engine {
                    engine.set_auto_low_latency_recording(enabled);
                }
                self.sync_needed = true;
                self.message = if enabled {
                    "Automatic recording mode enabled · latency-heavy native effects bypass while armed".into()
                } else {
                    "Automatic recording mode off · saved effects restored".into()
                };
                if let Err(error) = std::fs::write(
                    self.config_path("audio-settings.json"),
                    serde_json::to_vec_pretty(&self.settings).unwrap_or_default(),
                ) {
                    self.message
                        .push_str(&format!(" · Settings could not be saved: {error}"));
                }
            }
            UiAction::SetRecordingOffset(offset_ms) => {
                if self.pending_recording.is_some()
                    || self.audio_recording_batch.is_some()
                    || !self.takes.is_empty()
                    || self
                        .engine
                        .as_ref()
                        .is_some_and(|engine| engine.status().recording)
                {
                    self.message = "Finish recording before changing take placement".into();
                    return;
                }
                if let Err(error) = noctave_lab::recording_timing::validate_offset(offset_ms) {
                    self.message = error;
                    return;
                }
                self.settings.recording_offset_ms = offset_ms;
                match std::fs::write(
                    self.config_path("audio-settings.json"),
                    serde_json::to_vec_pretty(&self.settings).unwrap_or_default(),
                ) {
                    Ok(()) => {
                        self.message = format!(
                            "Future audio take placement {offset_ms:+.1} ms · positive moves earlier · WAV unchanged"
                        )
                    }
                    Err(error) => {
                        self.message = format!(
                            "Placement changed for this session; cannot save settings: {error}"
                        )
                    }
                }
            }
            UiAction::SaveSignatureTone { .. }
            | UiAction::GuitarTones(_)
            | UiAction::CompareReference { .. }
            | UiAction::StopReferenceComparison
            | UiAction::DetectTempo { .. }
            | UiAction::PreviewDetectedTempo
            | UiAction::StopTempoPreview
            | UiAction::ApplyDetectedTempo
            | UiAction::CloseTempoDetector
            | UiAction::PreviewChordMap { .. }
            | UiAction::StopChordMap => {
                unreachable!("Handled before project actions")
            }
            UiAction::SetTunerSettings(settings) => self.set_tuner_settings(settings),
            UiAction::SetTrackInput { track, source } => {
                if self.pending_recording.is_some()
                    || !self.takes.is_empty()
                    || self
                        .engine
                        .as_ref()
                        .is_some_and(|engine| engine.status().recording)
                {
                    self.message = "Finish recording before changing a track input.".into();
                    return;
                }
                if self.ui.set_track_input(track, source) {
                    self.sync();
                }
            }
            UiAction::NoteOn {
                track,
                note,
                velocity,
            } => self.note(track, note, velocity, true),
            UiAction::AuditionNote { track, note, velocity } => {
                self.cache_activity();
                if let Some(engine) = &self.engine { engine.audition_note(track, note, velocity); }
            }
            UiAction::NoteOff { track, note } => self.note(track, note, 0.0, false),
            UiAction::Panic => {
                for take in self.takes.values_mut() {
                    let beat = self
                        .engine
                        .as_ref()
                        .map(|e| e.status().position_beats)
                        .unwrap_or(take.start);
                    take.finish(beat);
                }
                if let Some(engine) = &self.engine {
                    engine.panic();
                }
                self.sustained.clear();
                self.deferred.clear();
                self.note_routes.clear();
                self.live_notes.held.clear();
            }
            UiAction::ConnectMidi { index } => {
                self.connect_midi(index, true);
            }
            UiAction::AnalyzeIdea { track } => self.analyze_idea(track),
            UiAction::AnalyzeIdeaStack => self.analyze_idea_stack(),
            UiAction::GenerateHarmony => self.generate_harmony(),
            UiAction::AnalyzeRhythm => self.start_rhythm_task(rhythm_app::RhythmTask::Analyze),
            UiAction::CalibrateDrums { class } => {
                self.start_rhythm_task(rhythm_app::RhythmTask::Calibrate(class))
            }
            UiAction::GenerateRhythm => self.start_rhythm_task(rhythm_app::RhythmTask::Generate),
            UiAction::PreviewRhythm { candidate } => {
                self.start_rhythm_task(rhythm_app::RhythmTask::Preview(candidate))
            }
            UiAction::ApplyRhythm { candidate } => {
                self.start_rhythm_task(rhythm_app::RhythmTask::Apply(candidate))
            }
            UiAction::CancelRhythm => self.cancel_rhythm(),
            UiAction::StopRhythmPreview => self.stop_rhythm_preview(),
            UiAction::ResetDrumCalibration => {
                self.cancel_rhythm();
                self.ui.checkpoint();
                self.ui.project.drum_calibration = Default::default();
                self.ui.project_changed();
                self.ui.set_rhythm_message("Calibration cleared; recordings and detected evidence preserved. Undo restores the bank.");
            }
            UiAction::ResetRhythmEdits => self.reset_rhythm_edits(),
            UiAction::GenerateAutoMix => self.request_auto_mix(),
            UiAction::CancelAutoMix => self.cancel_auto_mix(),
            UiAction::PreviewAutoMix { candidate } => self.request_auto_mix_preview(candidate),
            UiAction::StopAutoMixPreview => self.stop_auto_mix_preview(),
            UiAction::ApplyAutoMix { candidate } => self.request_auto_mix_apply(candidate),
            UiAction::LoadReferenceTrack { for_master } => self.load_reference_track(for_master),
            UiAction::AnalyzeClipAsReference { clip, for_master } => {
                self.analyze_clip_as_reference(clip, for_master)
            }
            UiAction::ClearReferenceTrack { for_master } => self.clear_reference_track(for_master),
            UiAction::AnalyzeMaster => self.request_master(false),
            UiAction::GenerateAutoMaster => self.request_master(true),
            UiAction::CancelMaster => self.cancel_master(),
            UiAction::PreviewMaster {
                candidate,
                selected,
            } => self.request_master_preview(candidate, selected),
            UiAction::StopMasterPreview => self.stop_master_preview(),
            UiAction::ApplyMaster {
                candidate,
                selected,
            } => self.request_master_apply(candidate, selected),
            UiAction::ApplyAutoMaster { candidate } => {
                let selected = self
                    .ui
                    .master_preview()
                    .and_then(|preview| preview.candidates.get(candidate))
                    .map(|candidate| (0..candidate.changes.len()).collect())
                    .unwrap_or_default();
                self.request_master_apply(candidate, selected);
            }
            UiAction::ResetMaster => self.reset_master(),
            UiAction::AnalyzeMix => self.request_mix_analysis(),
            UiAction::CancelMix => self.cancel_mix(),
            UiAction::PreviewMix { processed } => self.request_mix_preview(processed),
            UiAction::StopMixPreview => self.stop_mix_preview(),
            UiAction::ApplyMix { selected } => self.request_mix_apply(selected),
            UiAction::ResetMix => self.reset_mix(),
            UiAction::GenerateBass => self.generate_bass(),
            UiAction::GenerateAccompaniment {
                section,
                include_counterpoint,
            } => self.generate_accompaniment(section, include_counterpoint),
            UiAction::CancelAccompaniment => self.cancel_accompaniment(),
            UiAction::PreviewAccompaniment => self.preview_accompaniment(),
            UiAction::ApplyAccompaniment => self.apply_accompaniment(),
            UiAction::CancelBass => self.cancel_bass(),
            UiAction::PreviewBass { candidate } => self.preview_bass(candidate),
            UiAction::ApplyBass { candidate } => self.apply_bass(candidate),
            UiAction::StopBassPreview => self.stop_bass_preview(),
            UiAction::DuplicateSection {
                section,
                start_beat,
                variation,
            } => {
                if self.composition_recording()
                    || self.harmony_jobs.pending()
                    || self.bass_jobs.pending()
                {
                    self.ui.set_song_result(Err(
                        "Finish the take or generation before duplicating a section".into(),
                    ));
                } else {
                    match song::duplicate_section(&self.ui.project, section, start_beat, variation)
                    {
                        Ok((project, id)) => {
                            self.ui.checkpoint();
                            self.ui.project = project;
                            self.ui.project_changed();
                            self.ui.set_song_result(Ok(id));
                            self.sync_needed = true;
                        }
                        Err(error) => self.ui.set_song_result(Err(error)),
                    }
                }
            }
            UiAction::CleanCache => self.clean_cache(),
            UiAction::RetryAutoFreeze { track } => {
                let now = self.cache_runtime.now_ms();
                if !self.cache_runtime.planner.retry_failed(track, now) {
                    self.message =
                        "Retry becomes available 30 seconds after a failed render".into();
                }
            }
            UiAction::CancelHarmony => {
                self.harmony_jobs.cancel();
                self.bass_jobs.cancel();
                self.rhythm_jobs.cancel();
                self.rhythm_preview_checkpoint = None;
                self.ui.set_rhythm_pending(false);
                self.ui.set_bass_pending(false);
                self.ui.set_harmony_pending(false);
                self.ui.set_accompaniment_pending(false);
                self.message =
                    "Generation cancelled; arrangement and previous candidates preserved".into();
            }
            UiAction::PreviewHarmony { candidate } => self.preview_harmony(candidate),
            UiAction::ApplyHarmony { candidate } => self.apply_harmony(candidate),
            UiAction::StopHarmonyPreview => {
                self.stop_idea_preview(true);
            }
            UiAction::ReinterpretIdea { source } => self.reinterpret_idea(source),
            UiAction::PreviewIdea {
                source,
                mode,
                target,
            } => self.preview_idea(source, mode, target),
            UiAction::StopIdeaPreview => {
                self.stop_idea_preview(true);
            }
            UiAction::CancelAnalysis => {
                if self.analysis_jobs.cancel() {
                    self.message =
                        "Pitch analysis cancelled; source and previous interpretation preserved"
                            .into();
                }
            }
            UiAction::ApplyIdeaInterpretation { track } => {
                let Some(source) = idea_source(&self.ui.project, track, self.ui.selected_clip_id())
                else {
                    return;
                };
                let Some(result) = valid_idea_analysis(&self.ui.project, source.id).cloned() else {
                    self.message = "Source changed; analyze the layer again".into();
                    return;
                };
                if result.notes.is_empty() {
                    return;
                }
                let instrument = self
                    .ui
                    .idea_audition_track()
                    .and_then(|id| self.ui.project.find_track(id))
                    .cloned();
                self.ui.checkpoint();
                // The first Apply promotes its dedicated empty preview track
                // so a large sampler is loaded only once. Later alternatives
                // keep their own tracks and preserve every previous MIDI edit.
                let preview = self
                    .ui
                    .idea_preview_instrument_target(track)
                    .filter(|id| self.ui.idea_audition_track() == Some(*id));
                let id = preview.unwrap_or_else(|| self.ui.project.add_track(TrackKind::Midi));
                let clip_id = Uuid::new_v4();
                if let Some(target) = self.ui.project.find_track_mut(id) {
                    target.name = format!("{} · interpreted", source.name);
                    target.role = Some(result.role);
                    target.idea_preview_owner = None;
                    if let Some(instrument) = instrument {
                        target.plugin = instrument.plugin;
                        target.native_instrument = instrument.native_instrument;
                        target.string_layout = instrument.string_layout;
                    }
                    target.clips.push(Clip {
                        id: clip_id,
                        name: "Pitch interpretation".into(),
                        start_beat: source.start_beat,
                        length_beats: source.length_beats,
                        source_offset_beats: 0.0,
                        source_clip: Some(source.id),
                        audio_edit: Default::default(),
                        warp_source: None,
                        midi_controls: Vec::new(),
                        locked: false,
                        content: ClipContent::Midi {
                            notes: result.notes,
                        },
                    });
                }
                self.ui.project_changed();
                self.ui.select_clip(clip_id);
                self.sync_needed = true;
                self.message = if preview.is_some() {
                    "Preview is now an editable MIDI layer in Arrange, linked to the preserved Raw Idea; its instrument is reused.".into()
                } else {
                    "Created an editable MIDI alternative linked to the preserved source; previous MIDI edits remain unchanged.".into()
                };
            }
            UiAction::FreezeTrack { track } => {
                self.request_freeze(track, None);
            }
            UiAction::UnfreezeTrack { track } => {
                self.ui.checkpoint();
                if let Some(target) = self.ui.project.find_track_mut(track) {
                    target.render_cache = None;
                    target.region_caches.clear();
                    target.auto_freeze_allowed = false;
                    self.ui.project_changed();
                    self.sync_needed = true;
                    self.message = "Original instrument and MIDI restored".into();
                }
            }
            UiAction::FreezeRegion {
                track,
                kind,
                region_id,
                start_beat,
                end_beat,
            } => {
                self.request_freeze(
                    track,
                    Some(cache_app::RegionJobMeta {
                        kind,
                        region_id,
                        start_beat,
                        end_beat,
                    }),
                );
            }
            UiAction::UnfreezeRegion { track, region_id } => {
                self.ui.checkpoint();
                if let Some(target) = self.ui.project.find_track_mut(track) {
                    target
                        .region_caches
                        .retain(|rc| rc.region_id != region_id);
                    target.auto_freeze_allowed = false;
                    self.ui.project_changed();
                    self.sync_needed = true;
                    self.message = "Frozen region removed; original MIDI and instrument restored"
                        .into();
                }
            }
            UiAction::RunLoopbackTest => {
                if self.loopback_request.is_some() {
                    return;
                }
                if self.pending_recording.is_some()
                    || self.audio_recording_batch.is_some()
                    || !self.takes.is_empty()
                    || self
                        .engine
                        .as_ref()
                        .is_some_and(|e| {
                            let st = e.status();
                            st.recording || st.playing
                        })
                {
                    let msg =
                        "Stop playback and recording before measuring loopback latency".to_owned();
                    self.message = msg.clone();
                    self.loopback_result = Some(Err(msg));
                    return;
                }
                if let Some(engine) = &self.engine {
                    let request = Uuid::new_v4();
                    match engine.start_loopback_test(request) {
                        Ok(()) => {
                            self.loopback_request = Some((request, engine.settings.clone()));
                            self.loopback_result = None;
                            self.message =
                                "Playing loopback probe pulse… Connect output to input with a loopback cable."
                                    .into();
                        }
                        Err(error) => {
                            self.loopback_request = None;
                            self.loopback_result = Some(Err(error.clone()));
                            self.message = error;
                        }
                    }
                } else {
                    let msg = "No active audio engine for loopback calibration.".to_owned();
                    self.message = msg.clone();
                    self.loopback_result = Some(Err(msg));
                }
            }
            UiAction::CancelLoopbackTest => {
                if let Some((request, _)) = self.loopback_request.take() {
                    if let Some(engine) = &self.engine {
                        engine.cancel_loopback_test(request);
                    }
                    self.message = "Loopback latency test cancelled.".into();
                }
            }
            UiAction::ScanPluginFolder => {
                if !self.scan_running
                    && let Some(path) = self.file_dialog().pick_folder()
                {
                    self.scan_running = true;
                    let mut paths = plugins::default_search_paths();
                    paths.push(path);
                    let (tx, rx) = mpsc::channel();
                    self.jobs.push(rx);
                    self.message = "Scanning selected VST3 folder…".into();
                    std::thread::spawn(move || {
                        let _ = tx.send(JobResult::Scan(plugins::scan_plugins_with_report(&paths)));
                    });
                }
            }
        }
    }
    fn events(&mut self) {
        self.poll_separation();
        self.poll_transcription();
        if let Some(progress) = &self.export_progress
            && let Some(phase) = progress.try_iter().last()
            && self.export_cancellation.as_ref().is_some_and(|token| !token.load(Ordering::Acquire))
        {
            self.message = phase.label().into();
        }
        self.render_cancellations
            .retain(|token| Arc::strong_count(token) > 1);
        let events = self
            .engine
            .as_ref()
            .map(|e| e.events.try_iter().collect::<Vec<_>>())
            .unwrap_or_default();
        for event in events {
            match event {
                EngineEvent::Message(message) => self.message = message,
                EngineEvent::LoopbackMeasured(request, result) => self.apply_loopback_measurement(request, result),
                EngineEvent::PreviewFinished { request } => {
                    self.finish_idea_preview(request);
                }
                EngineEvent::CountInComplete {
                    request,
                    start_beat,
                    at,
                } => self.complete_count_in(request, start_beat, at),
                EngineEvent::CountInFailed { request, error } => self.fail_count_in(request, error),
                EngineEvent::InstrumentReady {
                    track_id,
                    path,
                    class_id,
                    outputs,
                } => {
                    if let Some(track) = self.ui.project.find_track_mut(track_id)
                        && track.plugin.as_ref().is_some_and(|plugin| {
                            plugin.path == path && plugin.class_id == class_id
                        })
                    {
                        refresh_noctave_layout(track);
                        self.instrument_outputs.insert(track_id, outputs);
                    }
                    if self
                        .pending_editors
                        .get(&track_id)
                        .is_some_and(|identity| identity == &(path.clone(), class_id.clone()))
                    {
                        self.pending_editors.remove(&track_id);
                        if self
                            .ui
                            .project
                            .find_track(track_id)
                            .and_then(|t| t.plugin.as_ref())
                            .is_some_and(|p| p.path == path && p.class_id == class_id)
                            && let Some(engine) = &self.engine
                        {
                            engine.open_editor(track_id);
                            self.cache_runtime.open_editors.insert(track_id);
                            engine.request_parameters(track_id);
                            self.message = "Instrument ready. Play the note editor or MIDI controller; press Record to capture a clip.".into();
                        }
                    }
                }
                EngineEvent::InstrumentFailed {
                    track_id,
                    path,
                    class_id,
                    error,
                } => {
                    self.instrument_outputs.remove(&track_id);
                    self.instrument_failed(track_id, path, class_id, error);
                }
                EngineEvent::EditorState { track_id, open } => {
                    if open {
                        self.cache_runtime.open_editors.insert(track_id);
                        self.cache_activity();
                    } else {
                        self.cache_runtime.open_editors.remove(&track_id);
                    }
                }
                EngineEvent::RecordingComplete {
                    track_id,
                    path,
                    start_beat,
                    frames,
                } => {
                    self.finish_audio_take(
                        Some(FinishedAudioTake {
                            track: track_id,
                            path,
                            start: start_beat,
                            frames,
                        }),
                        track_id,
                        None,
                    );
                }
                EngineEvent::RecordingFailed { track_id, error } => {
                    self.finish_audio_take(None, track_id, Some(error));
                }
                EngineEvent::Parameters { track_id, values } => {
                    self.mcp_params(Some(track_id), None, &values);
                    if self.ui.selected_track == Some(track_id) {
                        let previous = std::mem::take(&mut self.parameters);
                        let edits = self.ui.project.find_track(track_id)
                            .and_then(|track| track.plugin.as_ref()).map(|plugin| &plugin.parameters);
                        self.parameters = values
                            .into_iter()
                            .map(|p| {
                                let pending_value = edits.and_then(|edits| edits.get(&p.id).copied()).filter(|&value| {
                                    self.parameter_track == Some(track_id) && (p.value - value).abs() > 1e-6
                                        && previous.iter().any(|old| old.id == p.id && old.pending && old.value == value)
                                });
                                UiParameter {
                                id: p.id,
                                name: p.name,
                                value: pending_value.unwrap_or(p.value),
                                read_only: p.read_only,
                                can_automate: p.can_automate,
                                step_count: p.step_count,
                                pending: pending_value.is_some(),
                                default_value: p.default,
                                display: p.display,
                                unit: p.unit,
                                }
                            })
                            .collect();
                        self.parameter_track = Some(track_id);
                    }
                }
                EngineEvent::PluginState { track_id, reference, state } => {
                    if let Some(track) = self.ui.project.find_track_mut(track_id)
                        && let Some(plugin) = &mut track.plugin
                        && *plugin == reference
                    {
                        let changed = plugin.state != state || !plugin.parameters.is_empty();
                        plugin.state = state;
                        plugin.parameters.clear();
                        let layout_changed = refresh_noctave_layout(track);
                        if changed || layout_changed {
                            self.ui.project_changed();
                        }
                    }
                }
                EngineEvent::EffectParameters {
                    project_id,
                    target,
                    instance_id,
                    reference,
                    values,
                    sidechain_supported,
                    editor_open,
                } => {
                    if project_id == self.ui.project.id && effect_app::reference(&self.ui.project, target) == Some(&reference) { self.mcp_params(None, Some(target), &values); }
                    self.effect_parameters(
                        project_id,
                        target,
                        instance_id,
                        reference,
                        values,
                        sidechain_supported,
                        editor_open,
                    );
                }
                EngineEvent::EffectEditorState {
                    project_id,
                    target,
                    instance_id,
                    reference,
                    open,
                } => {
                    self.effect_editor_state(project_id, target, instance_id, reference, open);
                }
                EngineEvent::EffectPluginState {
                    project_id,
                    target,
                    instance_id,
                    reference,
                    state,
                } => {
                    self.effect_plugin_state(project_id, target, instance_id, reference, state);
                }
                EngineEvent::StateSnapshotComplete(result) => match result {
                    Ok(()) => {
                        if let Some(action) = self.snapshot.take() {
                            match action {
                                SnapshotAction::GuitarTone { project, track, capture } => {
                                    self.finish_tone_capture(project, track, capture);
                                }
                                SnapshotAction::Bounce { project, clip } => self.start_clip_bounce(project, clip),
                                SnapshotAction::ExternalDrums(request) => {
                                    self.apply_drum_rack(request)
                                }
                                SnapshotAction::Save(path) => self.save_now(path),
                                SnapshotAction::Export(path, format) => self.export(path, format),
                                SnapshotAction::ExportBundle(path, kind, options) => {
                                    self.export_with_options(path, kind, options)
                                }
                                SnapshotAction::Master(auto) => {
                                    self.ui.set_master_pending(false);
                                    self.generate_master(auto);
                                }
                                SnapshotAction::MasterPreview(candidate, selected) => {
                                    self.ui.set_master_pending(false);
                                    self.preview_master(candidate, &selected);
                                }
                                SnapshotAction::MasterApply(candidate, selected) => {
                                    self.ui.set_master_pending(false);
                                    self.apply_master(candidate, &selected);
                                }
                                SnapshotAction::ReferenceComparison(request) => {
                                    self.prepare_reference_comparison(request)
                                }
                                SnapshotAction::Recovery(path) => {
                                    if let Err(e) = self.ui.project.save_recovery(path) {
                                        self.message = e
                                    }
                                }
                                SnapshotAction::Freeze(track, region) => {
                                    self.start_cache_render_region(track, region, false)
                                }
                                SnapshotAction::AutoMix => {
                                    self.ui.set_auto_mix_pending(false);
                                    self.generate_auto_mix();
                                }
                                SnapshotAction::AutoMixPreview(candidate) => {
                                    self.ui.set_auto_mix_pending(false);
                                    self.preview_auto_mix(candidate);
                                }
                                SnapshotAction::AutoMixApply(candidate) => {
                                    self.ui.set_auto_mix_pending(false);
                                    self.apply_auto_mix(candidate);
                                }
                                SnapshotAction::Mix => self.analyze_mix(),
                                SnapshotAction::MixPreview(processed) => {
                                    self.ui.set_mix_pending(false);
                                    self.preview_mix(processed);
                                }
                                SnapshotAction::MixApply(selected) => {
                                    self.ui.set_mix_pending(false);
                                    self.apply_mix(&selected);
                                }
                                SnapshotAction::CancelledMix => {}
                                SnapshotAction::AutoFreeze {
                                    track,
                                    signature,
                                    region,
                                } => self.finish_auto_snapshot(track, &signature, region),
                                SnapshotAction::CloseCheck => self.resolve_close_check(),
                            }
                        }
                    }
                    Err(e) => {
                        if matches!(self.snapshot, Some(SnapshotAction::ReferenceComparison(_))) {
                            self.stop_idea_preview(true);
                            self.ui.reference_message_text = format!("Could not read plugin state: {e}");
                        }
                        if matches!(
                            self.snapshot,
                            Some(
                                SnapshotAction::Master(_)
                                    | SnapshotAction::MasterPreview(_, _)
                                    | SnapshotAction::MasterApply(_, _)
                            )
                        ) {
                            self.ui
                                .set_master_result(Err(format!("Instrument snapshot failed: {e}")));
                        }
                        if matches!(
                            self.snapshot,
                            Some(
                                SnapshotAction::Mix
                                    | SnapshotAction::MixPreview(_)
                                    | SnapshotAction::MixApply(_)
                                    | SnapshotAction::CancelledMix
                            )
                        ) {
                            self.ui
                                .set_mix_result(Err(format!("Instrument snapshot failed: {e}")));
                        }
                        if matches!(
                            self.snapshot,
                            Some(
                                SnapshotAction::AutoMix
                                    | SnapshotAction::AutoMixPreview(_)
                                    | SnapshotAction::AutoMixApply(_)
                            )
                        ) {
                            self.ui.set_auto_mix_result(Err(format!(
                                "Instrument snapshot failed: {e}"
                            )));
                        }
                        self.last_snapshot_error = Some(e.clone());
                        if let Some(SnapshotAction::AutoFreeze {
                            track,
                            signature,
                            region,
                        }) = &self.snapshot
                        {
                            self.fail_auto_snapshot(*track, &signature.clone(), *region, &e);
                        }
                        if matches!(self.snapshot, Some(SnapshotAction::CloseCheck))
                            && self.close_check_pending
                        {
                            self.close_check_pending = false;
                            self.close_prompt = true;
                            self.close_recovery_error = Some(e.clone());
                        }
                        if self.close_after_save {
                            self.close_after_save = false;
                            self.close_recovery_error = Some(e.clone());
                        }
                        self.snapshot = None;
                        self.after_save = None;
                        self.message =
                            format!("Plugin state snapshot failed; session kept open: {e}");
                    }
                },
            }
        }
        let mut results = Vec::new();
        self.jobs.retain(|rx| match rx.try_recv() {
            Ok(result) => {
                results.push(result);
                false
            }
            Err(mpsc::TryRecvError::Empty) => true,
            Err(mpsc::TryRecvError::Disconnected) => false,
        });
        for result in results {
            match result {
                JobResult::Scan(mut report) => {
                    self.scan_running = false;
                    plugins::prioritize_bundled_instruments(&mut report.plugins);
                    self.message = format!(
                        "Found {} VST3 classes; {} skipped. See plugin-scan.json.",
                        report.plugins.len(),
                        report.issues.len()
                    );
                    let _ = std::fs::write(
                        self.config_path("plugin-scan.json"),
                        serde_json::to_vec_pretty(&report).unwrap_or_default(),
                    );
                    let _ = std::fs::write(
                        self.config_path("plugins-cache.json"),
                        serde_json::to_vec_pretty(&report).unwrap_or_default(),
                    );
                    self.plugins = report.plugins;
                    self.browser_plugins = browser_plugins(&self.plugins);
                    let relink = plugins::relink_project(&mut self.ui.project, &self.directory, &self.plugins);
                    if relink.changed() {
                        for track in &mut self.ui.project.tracks {
                            refresh_noctave_layout(track);
                        }
                        self.ui.dirty = true;
                        self.sync_needed = true;
                        self.message.push_str(&format!(" Relinked {} VST3 paths.", relink.relinked));
                        if relink.migrated_sections > 0 {
                            self.message.push_str(&format!(" · Migrated {} instrument(s) to Noctave Orchestra", relink.migrated_sections));
                        }
                        if relink.replaced > 0 {
                            self.message.push_str(" Retired Guitar/Bass presets were replaced with sampled defaults.");
                        }
                    }
                }
                JobResult::Export(result) => {
                    self.export_running = false;
                    self.export_cancellation = None;
                    self.export_progress = None;
                    self.message = match result {
                        Ok(report) => format!(
                            "Export complete: {} files in {}",
                            report.files.len(),
                            report.destination.display()
                        ),
                        Err(e) => e,
                    };
                }
                JobResult::Bounce(directory, result) => self.finish_clip_bounce(directory, result),
                JobResult::WarpSnap { request, marker, result } => self.finish_warp_snap(request, marker, result),
                JobResult::Analysis {
                    request,
                    project,
                    track,
                    source,
                    signature,
                    result,
                } => {
                    if !self.analysis_jobs.finish(request) {
                        continue;
                    }
                    match result {
                        Ok(result) => {
                            self.store_idea_analysis(project, track, source, signature, result);
                        }
                        Err(e) => {
                            self.message = e;
                        }
                    }
                }
                JobResult::Freeze {
                    session,
                    project,
                    track,
                    signature,
                    region,
                    auto,
                    cancelled,
                    record,
                    usage,
                    result,
                } => {
                    self.finish_cache_render(
                        session, project, track, signature, region, auto, cancelled, record, usage,
                        result,
                    );
                }
                JobResult::CacheMaintenance { session, result } => {
                    self.finish_cache_maintenance(session, result);
                }
                JobResult::Rhythm {
                    request,
                    project,
                    source,
                    source_signature,
                    input_signature,
                    result,
                } => {
                    self.finish_rhythm_task(
                        request,
                        project,
                        source,
                        &source_signature,
                        &input_signature,
                        result,
                    );
                }
                JobResult::AutoMix {
                    request,
                    project,
                    result,
                } => {
                    self.finish_auto_mix(request, project, result);
                }
                JobResult::Master {
                    request,
                    project,
                    result,
                } => self.finish_master(request, project, result),
                JobResult::ReferenceAnalyzed {
                    project,
                    for_master,
                    result,
                } => self.finish_reference_analysis(project, for_master, result),
                JobResult::ReferenceReady { request, result } => {
                    self.finish_reference_comparison(request, result);
                }
                JobResult::TempoFitReady { request, directory, result } => {
                    self.finish_audio_tempo_fit(request, &directory, result);
                }
                JobResult::TempoDetected { request, result } => {
                    self.finish_tempo_detection(request, result);
                }
                JobResult::TempoPreviewReady { request, result } => {
                    self.finish_tempo_preview(request, result);
                }
                JobResult::Mix {
                    request,
                    project,
                    result,
                } => {
                    self.finish_mix(request, project, result);
                }
                JobResult::Bass {
                    request,
                    project,
                    result,
                } => {
                    self.finish_bass(request, project, result);
                }
                JobResult::Accompaniment {
                    request,
                    project,
                    result,
                } => {
                    self.finish_accompaniment(request, project, result);
                }
                JobResult::AnalysisStack {
                    request,
                    project,
                    result,
                } => {
                    self.finish_stack_analysis(request, project, result);
                }
                JobResult::Harmony {
                    request,
                    project,
                    result,
                } => {
                    self.finish_harmony(request, project, result);
                }
            }
        }
    }
}

fn load_tuner_settings(path: &Path) -> TunerSettings {
    let settings: TunerSettings = std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    TunerSettings {
        enabled: false,
        ..settings.sanitized()
    }
}

#[cfg(feature = "ui-screenshot")]
fn tuner_screenshot_fixture(mut view: AudioView) -> AudioView {
    use noctave_lab::tuner::{TunerDetector, TunerReading, TunerSource};
    static READING: std::sync::OnceLock<TunerReading> = std::sync::OnceLock::new();
    let settings = TunerSettings {
        enabled: true,
        source: TunerSource::Input2,
        reference_hz: 440.0,
        preset: Default::default(),
    };
    // Offline screenshots use the real detector on an explicitly synthetic
    // single-string fixture; they do not open an input device or fake a lock.
    let reading = READING.get_or_init(|| {
        let mut detector = TunerDetector::new(48_000);
        detector.configure(settings);
        let samples: Vec<f32> = (0..24_000)
            .map(|index| {
                let phase = std::f64::consts::TAU * 82.45 * index as f64 / 48_000.0;
                (0.2 * phase.sin() + 0.1 * (2.0 * phase).sin()) as f32
            })
            .collect();
        detector.process(&samples)
    });
    view.tuner_settings = settings;
    view.tuner_reading = Some(*reading);
    view.active_engine = true;
    view.input_channels = 2;
    view.input_pair = [0, 1];
    view.input_channel_names = vec![
        "Offline fixture".into(),
        "Synthesized E2 · offline fixture".into(),
    ];
    view.message = "Offline tuner fixture · synthesized E2".into();
    view
}

fn browser_plugins(plugins: &[plugins::PluginDescriptor]) -> std::sync::Arc<[UiPlugin]> {
    plugins
                .iter()
                .filter(|p| p.is_instrument() || p.is_effect())
                .map(|p| UiPlugin {
                    path: p.path.to_string_lossy().into_owned(),
                    class_id: p.class_id.clone(),
                    name: p.name.clone(),
                    vendor: p.vendor.clone(),
                    is_effect: p.is_effect(),
                })
                .collect()
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Exercise the real Apply handler on the native UI thread, using an
        // isolated runtime directory. This probe never opens a user session.
        #[cfg(feature = "ui-screenshot")]
        if std::env::var_os("DAW_AUDIO_APPLY_CHECK").is_some() {
            self.screenshot_frames += 1;
            if matches!(self.screenshot_frames, 20 | 180 | 340 | 100 | 260 | 420) {
                let asio = matches!(self.screenshot_frames, 20 | 180 | 340);
                let mut settings = audio_check_settings(asio);
                if let Ok(rate) = std::env::var("DAW_AUDIO_APPLY_CHECK_RATE") {
                    settings.sample_rate = rate.parse().unwrap_or(48000);
                }
                self.perform(UiAction::ConfigureAudio {
                    backend: settings.backend,
                    raw_input: settings.raw_input,
                    low_latency: settings.low_latency,
                    input_pair: settings.input_pair,
                    output_pair: settings.output_pair,
                    input_device: settings.input_device,
                    output_device: settings.output_device,
                    sample_rate: settings.sample_rate,
                    buffer_size: settings.buffer_size,
                    playback_buffer_periods: settings.playback_buffer_periods,
                });
                println!(
                    "{}",
                    serde_json::json!({"apply_frame": self.screenshot_frames,
                    "success": self.engine.is_some(), "message": self.message})
                );
            }
            if matches!(self.screenshot_frames, 80 | 160 | 240 | 320 | 400 | 460) {
                if let Some(engine) = &self.engine {
                    println!("{}", audio_check_report(engine));
                }
                if self.screenshot_frames == 460 {
                    println!("{}", serde_json::json!({"validation_complete":true}));
                    self.closing = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    return;
                }
            }
        }
        #[cfg(feature = "ui-screenshot")]
        if std::env::var_os("DAW_TEST_CLOSE").is_some() {
            self.screenshot_frames += 1;
            if self.screenshot_frames == 20 {
                eprintln!(
                    "Close probe: frame 20, {} pending editors",
                    self.pending_editors.len()
                );
            }
            if self.screenshot_frames >= 20
                && self.pending_editors.is_empty()
                && self.close_request.is_none()
                && !self.close_prompt
                && !self.close_check_pending
                && !self.closing
            {
                self.request_close();
            }
        }
        #[cfg(feature = "ui-screenshot")]
        if let Ok(path) = std::env::var("DAW_SCREENSHOT_TO") {
            self.screenshot_frames += 1;
            let capture_frame = if matches!(
                std::env::var("DAW_SCREENSHOT_VIEW").as_deref(),
                Ok("recording" | "playback")
            ) {
                80
            } else {
                20
            };
            if self.screenshot_frames == capture_frame {
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
            }
            let capture = ctx.input(|i| {
                i.events.iter().find_map(|e| {
                    if let egui::Event::Screenshot { image, .. } = e {
                        Some(image.clone())
                    } else {
                        None
                    }
                })
            });
            if let Some(capture) = capture {
                let bytes: Vec<u8> = capture.pixels.iter().flat_map(|p| p.to_array()).collect();
                if let Err(e) = image::save_buffer_with_format(
                    path,
                    &bytes,
                    capture.width() as u32,
                    capture.height() as u32,
                    image::ColorType::Rgba8,
                    image::ImageFormat::Png,
                ) {
                    eprintln!("Screenshot failed: {e}");
                }
                self.closing = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                return;
            }
        }
        self.poll_opening_audio();
        self.events();
        self.poll_mcp();
        self.poll_library_render(ctx);
        let restart_required = self.engine.as_ref().is_some_and(|engine| {
            noctave_lab::asio_audio::needs_restart(&engine.control_panel_device())
        });
        self.advance_audio_restart(restart_required);
        if self.close_request.is_none()
            && !self.close_prompt
            && !self.close_check_pending
            && !self.closing
            && self.audio_restart.is_none()
            && !self.cache_runtime.locked()
        {
            self.refresh_midi();
            self.route_midi();
        }
        if self.sync_needed {
            self.sync();
        }
        let parameter_target = self
            .ui
            .selected_track
            .filter(|_| self.ui.instrument_parameters_visible());
        if parameter_target != self.parameter_track
            || self.last_parameters.elapsed() > Duration::from_secs(2)
        {
            if parameter_target != self.parameter_track {
                self.parameters.clear();
                self.parameter_track = parameter_target;
            }
            if let Some(id) = parameter_target
                && let Some(engine) = &self.engine
            {
                engine.request_parameters(id);
            }
            self.last_parameters = Instant::now();
        }
        self.refresh_effect_controls();
        let status = self.engine.as_ref().map(|e| e.status()).unwrap_or_default();
        self.tick_cache();
        let view = AudioView {
            tuner_settings: self.tuner_settings,
            tuner_reading: status.tuner_reading,
            cache_status: self.cache_status(),
            audio_error: self.audio_error.clone(),
            active_engine: self.engine.is_some(),
            chord_map_preview_index: status.chord_map_preview_index,
            performance: self.performance.poll(),
            playback_start: self.playback_start,
            playing: status.playing,
            recording: status.recording
                || !self.takes.is_empty()
                || self.pending_recording.is_some()
                || self.audio_recording_batch.is_some(),
            count_in_beats_remaining: status.count_in_beats_remaining,
            metronome: self.metronome,
            position_beats: if self.engine.is_some() { status.position_beats } else { self.playback_start },
            peak_left: status.output_peak_left,
            peak_right: status.output_peak_right,
            channel_peaks: status.channel_peaks,
            input_peak: status.input_peak,
            input_raw_peak: status.input_raw_peak,
            input_peak_channels: status.input_peak_channels,
            input_channels: status.input_channels,
            input_channel_available: status.input_channel_available,
            monitor_buffer_frames: status.monitor_buffer_frames,
            monitor_rebuffers: status.monitor_rebuffers,
            backend: self.settings.backend,
            device_backend: self.audio_browser_backend,
            raw_input: self.settings.raw_input,
            low_latency: self.settings.low_latency,
            input_pair: self.settings.input_pair,
            output_pair: self.settings.output_pair,
            input_channel_names: self
                .engine
                .as_ref()
                .map(|engine| engine.input_channel_names.clone())
                .unwrap_or_default(),
            output_channel_names: self
                .engine
                .as_ref()
                .map(|engine| engine.output_channel_names.clone())
                .unwrap_or_default(),
            available_sample_rates: self
                .engine
                .as_ref()
                .map(|engine| engine.supported_sample_rates.clone())
                .unwrap_or_default(),
            capture_diagnostics: status.capture_diagnostics.clone(),
            playback_diagnostics: status.playback_diagnostics.clone(),
            direct_monitor: status.direct_monitor,
            monitoring_active: status.monitoring_active,
            wet_monitoring: status.wet_monitoring,
            monitor_effect_latency_frames: status.monitor_effect_latency_frames,
            recording_offset_ms: self.settings.recording_offset_ms,
            playback_buffer_periods: self.settings.playback_buffer_periods,
            external_drum_pending: matches!(self.snapshot, Some(SnapshotAction::ExternalDrums(_))),
            auto_low_latency_recording: self.settings.auto_low_latency_recording,
            low_latency_recording_active: status.recording_mode.active,
            low_latency_bypassed_effects: status.recording_mode.bypassed_effects.clone(),
            input_processing: self.settings.input_processing,
            estimated_monitor_latency_ms: status.estimated_monitor_latency_ms,
            input_buffer_frames: status.input_buffer_frames,
            output_queue_frames: status.output_queue_frames,
            output_target_frames: status.output_target_frames,
            input_drops: status.input_drops,
            audio_take: status.recording_preview.clone(),
            audio_takes: status.recording_previews.clone(),
            sample_rate: self.settings.sample_rate,
            buffer_size: self.settings.buffer_size,
            actual_buffer_size: status.output_engine_period,
            input_device: self
                .engine
                .as_ref()
                .and_then(|e| e.input_name.clone())
                .or_else(|| self.settings.input_device.clone())
                .unwrap_or_default(),
            output_device: self
                .engine
                .as_ref()
                .map(|e| e.output_name.clone())
                .or_else(|| self.settings.output_device.clone())
                .unwrap_or_default(),
            input_devices: self.inputs.clone(),
            output_devices: self.outputs.clone(),
            underruns: status.underruns,
            plugins: self.browser_plugins.clone(),
            parameters: if self.ui.show_bottom_dock
                && self.ui.bottom_tab == noctave_lab::ui::BottomTab::Instrumen
            {
                self.parameters.clone()
            } else {
                Vec::new()
            },
            instrument_outputs: self.ui.selected_track.and_then(|track| self.instrument_outputs.get(&track))
                .cloned().unwrap_or_default(),
            effect_parameters: if self.ui.show_bottom_dock
                && self.ui.bottom_tab == noctave_lab::ui::BottomTab::Efek
            {
                self.effect_controls.parameters.clone()
            } else {
                Vec::new()
            },
            effect_parameter_target: self.effect_controls.target,
            effect_editor_open: self.effect_controls.editor_open,
            effect_sidechain_supported: self.effect_controls.sidechain_supported,
            message: self.message.clone(),
            midi_inputs: self.midi_ports.iter().map(|p| p.name.clone()).collect(),
            midi_selected: self.midi_selected,
            midi_drops: self.midi.as_ref().map(|m| m.dropped_events()).unwrap_or(0),
            midi_take: self
                .takes
                .get(&self.ui.selected_track.unwrap_or(Uuid::nil()))
                .or_else(|| self.takes.values().next())
                .map(|take| take.preview(status.position_beats)),
            midi_takes: self
                .takes
                .values()
                .map(|take| take.preview(status.position_beats))
                .collect(),
            live_notes: self.live_notes.pitches(),
            analysis: self.selected_idea_analysis(),
            analysis_pending: self.analysis_jobs.pending(),
            separation: self.separation.view.clone(),
            transcription: self.transcription.view.clone(),
            export_pending: self.export_running
                || matches!(
                    self.snapshot,
                    Some(SnapshotAction::Export(_, _) | SnapshotAction::ExportBundle(_, _, _) | SnapshotAction::Bounce { .. })
                ),
            idea_preview: self.idea_preview
                .filter(|_| self.ui.reference_comparison.is_none()
                    && !self.ui.tempo_detect_dialog.as_ref().is_some_and(|draft|
                        draft.phase == noctave_lab::ui::TempoDetectPhase::Previewing))
                .map(|preview| UiIdeaPreview { source: preview.source, mode: preview.mode }),
            loopback_running: self.loopback_request.is_some(),
            loopback_result: self.loopback_result.clone(),
        };
        #[cfg(feature = "ui-screenshot")]
        let view = if std::env::var_os("DAW_SCREENSHOT_OFFLINE").is_some()
            && std::env::var("DAW_SCREENSHOT_VIEW").as_deref() == Ok("tuner")
        {
            tuner_screenshot_fixture(view)
        } else {
            view
        };
        let actions = if self.cache_runtime.locked() {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.heading("Cache maintenance");
                ui.spinner();
                ui.label(&self.cache_runtime.status);
                ui.label(
                    "Preserving the current project and Undo sources while the worker finishes.",
                );
            });
            Vec::new()
        } else {
            self.ui.show(ctx, &view)
        };
        if let Some(engine) = &self.engine {
            engine.set_monitor_mono(self.ui.monitor_mono);
        }
        if self.close_request.is_none()
            && !self.close_prompt
            && !self.close_check_pending
            && !self.closing
        {
            for action in actions {
                self.perform(action);
            }
        }
        if !self.ui.tuner_open && self.tuner_settings.enabled {
            self.set_tuner_settings(TunerSettings { enabled: false, ..self.tuner_settings });
        }
        if !self.ui.tempo_fit_pending {
            self.tempo_fit_jobs.cancel();
        }
        if self.ui.reference_comparison.is_some_and(|comparison| {
            self.ui.assistant_modal != if comparison.for_master {
                noctave_lab::ui::AssistantModal::Master
            } else {
                noctave_lab::ui::AssistantModal::AutoMix
            }
        }) {
            self.stop_idea_preview(true);
        }
        if self.ui.dirty
            && self.last_autosave.elapsed() > Duration::from_secs(20)
            && self.idea_preview.is_none()
            && !view.recording
            && self.snapshot.is_none()
            && !self.cache_runtime.maintenance
            && self.close_request.is_none()
            && !self.close_prompt
            && !self.close_check_pending
            && !self.closing
        {
            let path = self.recovery_document();
            if let Some(engine) = &self.engine {
                self.snapshot = Some(SnapshotAction::Recovery(path));
                engine.request_states();
            } else if let Err(e) = self.ui.project.save_recovery(path) {
                self.message = format!("Recovery write failed: {e}");
            }
            self.last_autosave = Instant::now();
        }
        if ctx.input(|i| i.viewport().close_requested()) && !self.closing {
            if self.close_request.is_none() && !self.close_prompt && !self.close_check_pending {
                self.request_close();
            }
            self.advance_close();
            if !self.closing {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
        } else {
            self.advance_close();
        }
        self.show_close_recovery_error(ctx);
        if self.closing {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        // Input, meters and recording need a fast paint loop. A stopped session
        // still polls external editors and jobs without a permanent 60 Hz redraw.
        let idle = !view.playing && !view.recording && view.live_notes.is_empty()
            && !self.ui.tuner_open && self.idea_preview.is_none()
            && !ctx.input(|i|i.pointer.any_down()||!i.events.is_empty());
        ctx.request_repaint_after(Duration::from_millis(if idle {33} else {16}));
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        egui::Rgba::from(egui::Color32::from_rgb(237, 245, 251)).to_array()
    }
}

fn audio_check_settings(asio: bool) -> AudioSettings {
    let driver = asio.then(|| "ASIO4ALL v2".to_owned());
    AudioSettings {
        backend: if asio {
            AudioBackend::Asio
        } else {
            AudioBackend::System
        },
        input_device: driver.clone(),
        output_device: driver,
        buffer_size: 128,
        ..AudioSettings::default()
    }
}

fn audio_check_report(engine: &Engine) -> serde_json::Value {
    let status = engine.status();
    serde_json::json!({
        "output":engine.output_name, "input":engine.input_name,
        "rate":engine.settings.sample_rate, "requested_buffer":engine.settings.buffer_size,
        "device_callback_frames":status.output_buffer_frames,
        "input_callback_frames":status.input_buffer_frames,
        "input_engine_period":status.input_engine_period,
        "output_engine_period":status.output_engine_period,
        "output_queue_frames":status.output_queue_frames,
        "output_target_frames":status.output_target_frames,
        "playback_buffer_periods":engine.settings.playback_buffer_periods,
        "recording_offset_ms":engine.settings.recording_offset_ms,
        "auto_low_latency_recording":engine.settings.auto_low_latency_recording,
        "low_latency_recording_active":status.recording_mode.active,
        "low_latency_bypassed_effects":status.recording_mode.bypassed_effects,
        "estimated_monitor_latency_ms":status.estimated_monitor_latency_ms,
        "backend":engine.settings.backend.label(),
        "input_channel_names":engine.input_channel_names,
        "output_channel_names":engine.output_channel_names,
        "direct_monitor":status.direct_monitor,
        "monitoring_active":status.monitoring_active,
        "wet_monitoring":status.wet_monitoring,
        "monitor_effect_latency_frames":status.monitor_effect_latency_frames,
        "driver_restart_required":noctave_lab::asio_audio::needs_restart(&engine.control_panel_device()),
        "driver_change_reasons":noctave_lab::asio_audio::pending_changes(&engine.control_panel_device()),
        "supported_sample_rates":engine.supported_sample_rates,
        "direct_monitor_underruns":status.direct_monitor_underruns,
        "capture_raw":status.capture_diagnostics.as_ref().map(|info|info.raw),
        "capture_period":status.capture_diagnostics.as_ref().map(|info|info.period_frames),
        "input_channels":status.input_channels,
        "input_peak_channels":status.input_peak_channels,
        "input_channel_available":status.input_channel_available,
        "monitor_buffer_frames":status.monitor_buffer_frames,
        "monitor_rebuffers":status.monitor_rebuffers,
        "input_raw_peak":status.input_raw_peak, "input_peak":status.input_peak,
        "output_peak":status.output_peak,
        "input_drops":status.input_drops, "underruns":status.underruns,
    })
}

fn cli(args: &[String]) -> Result<bool, String> {
    match args.first().map(String::as_str) {
        Some("--version" | "-V") => {
            println!("Noctave Lab {}", env!("CARGO_PKG_VERSION"));
            Ok(true)
        }
        Some("--export-worker") => {
            noctave_lab::export_worker::worker_entry(Path::new(args.get(1).ok_or("Provide a render worker directory")?))?;
            Ok(true)
        }
        Some("--vst-guard-check"|"--noctave-programs") => {
            let path=Path::new(args.get(1).ok_or("Expected plug-in path")?);
            if args[0]=="--vst-guard-check"{plugins::isolation::check(path)?}else{plugins::isolation::catalog(path)?}
            Ok(true)
        }
        Some("--studio-check") => {
            let mut checked=0;
            for d in plugins::bundled_instruments(){
                if !noctave_lab::audition::banks().iter().any(|b|b.class==d.class_id){continue;}
                let name=d.name.clone();
                let sound=noctave_lab::audition::Sound::Program{class_id:d.class_id.clone(),index:1};
                match noctave_lab::audition::render(sound,Some(d),48000){
                    Ok(_)=>{println!("{name} OK");checked+=1}
                    Err(error)=>eprintln!("{name}: {error}"),
                }
            }
            if checked!=noctave_lab::audition::banks().len(){return Err(format!("{checked} instruments passed"))}
            Ok(true)
        }
        Some("--vst-worker") => {plugins::isolation::worker()?; Ok(true)}
        Some("--vst3-probe") => {
            plugins::probe_cli(Path::new(args.get(1).ok_or("Provide a VST3 path")?))?;
            Ok(true)
        }
        Some("--vst3-smoke") => {
            let report = plugins::smoke_test(Path::new(args.get(1).ok_or("Provide a VST3 path")?))?;
            println!(
                "{}",
                serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?
            );
            Ok(true)
        }
        Some("--scan-vst3") => {
            let paths = if args.len() > 1 {
                args[1..].iter().map(PathBuf::from).collect()
            } else {
                plugins::default_search_paths()
            };
            let report = plugins::scan_plugins_with_report(&paths);
            println!(
                "{}",
                serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?
            );
            Ok(true)
        }
        Some("--list-devices") => {
            let (input, output) = audio::device_names();
            println!(
                "{}",
                serde_json::json!({"input":input,"output":output,"midi":midi_io::input_ports().unwrap_or_default().iter().map(|p|&p.name).collect::<Vec<_>>() })
            );
            Ok(true)
        }
        Some("--export" | "--export-stems" | "--export-parts") => {
            let path = Path::new(args.get(1).ok_or("Provide a project JSON path")?);
            let dest = Path::new(args.get(2).ok_or("Provide an output WAV/FLAC path")?);
            let project = Project::load(path)?;
            let kind = match args[0].as_str() {
                "--export-stems" => export::ExportKind::Stems,
                "--export-parts" => export::ExportKind::GeneratedParts,
                _ => export::ExportKind::Mix,
            };
            let quality = if args.iter().any(|arg| arg == "--draft") {
                export::RenderQuality::Draft
            } else {
                export::RenderQuality::HighQuality
            };
            let format = if args.iter().any(|arg| arg == "--flac")
                || dest
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("flac"))
            {
                export::ExportFormat::Flac
            } else {
                export::ExportFormat::Wav
            };
            let rate = args
                .windows(2)
                .find(|pair| pair[0] == "--rate")
                .map(|pair| pair[1].parse::<u32>().map_err(|_| "Invalid --rate"))
                .transpose()?
                .unwrap_or(48_000);
            let selection = if let Some(index) = args.iter().position(|arg| arg == "--range") {
                let parse = |offset: usize| {
                    args.get(index + offset).ok_or("--range needs start and end beats")?
                        .parse::<f64>().map_err(|_| "Invalid --range beat")
                };
                Some(export::ExportSelection {
                    range: [parse(1)?, parse(2)?],
                    include_tail: args.iter().any(|arg| arg == "--tail"),
                })
            } else {
                None
            };
            let report = export::export_audio(
                &project,
                path.parent().unwrap_or(Path::new(".")),
                dest,
                kind,
                export::ExportOptions {
                    quality,
                    sample_rate: rate,
                    format,
                    selection,
                },
                &AtomicBool::new(false),
            )?;
            println!(
                "Exported {} files to {}",
                report.files.len(),
                dest.display()
            );
            Ok(true)
        }
        Some("--audio-check") => {
            let asio = args.iter().any(|arg| arg == "--asio");
            let mut settings = audio_check_settings(asio);
            if let Some(frames) = args.windows(2).find(|pair| pair[0] == "--buffer") {
                settings.buffer_size = frames[1]
                    .parse::<u32>()
                    .map_err(|_| "Invalid --buffer")?
                    .clamp(64, 2048);
            }
            if args.iter().any(|arg| arg == "--input2") {
                settings.input_processing.channel = audio::InputChannel::Mono2;
            }
            if let Some(rate) = args.windows(2).find(|pair| pair[0] == "--rate") {
                settings.sample_rate = rate[1].parse().map_err(|_| "Invalid --rate")?;
            }
            let mut engine = Engine::new(settings)?;
            #[cfg(feature = "ui-screenshot")]
            if args.iter().any(|arg| arg == "--monitor-check") {
                engine.validate_monitor_path()?;
            }
            let seconds = args
                .get(1)
                .and_then(|arg| arg.parse::<u64>().ok())
                .unwrap_or(2)
                .clamp(1, 60);
            let deadline = Instant::now() + Duration::from_secs(seconds);
            let mut restarts = 0;
            while Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
                if noctave_lab::asio_audio::needs_restart(&engine.control_panel_device()) {
                    if restarts == 2 {
                        return Err("ASIO repeatedly requested reset during the diagnostic".into());
                    }
                    let settings = engine.settings.clone();
                    drop(engine);
                    engine = Engine::new(settings)?;
                    #[cfg(feature = "ui-screenshot")]
                    if args.iter().any(|arg| arg == "--monitor-check") {
                        engine.validate_monitor_path()?;
                    }
                    restarts += 1;
                }
            }
            let mut report = audio_check_report(&engine);
            report["automatic_restarts"] = serde_json::json!(restarts);
            println!("{report}");
            Ok(true)
        }
        Some("--audio-switch-check") => {
            let cycles = args
                .get(1)
                .and_then(|arg| arg.parse::<usize>().ok())
                .unwrap_or(3)
                .clamp(1, 5);
            for cycle in 0..cycles {
                for asio in [false, true, false] {
                    let engine = Engine::new(audio_check_settings(asio))?;
                    std::thread::sleep(Duration::from_secs(1));
                    println!(
                        "{}",
                        serde_json::json!({"cycle":cycle + 1,"status":audio_check_report(&engine)})
                    );
                    drop(engine);
                }
            }
            Ok(true)
        }
        _ => Ok(false),
    }
}
/// Hydrate only identified Noctave instruments. Actual captured tuning wins over
/// an old UI layout; a valid persisted layout remains usable until a fresh
/// snapshot is available. This never edits pitches or fabricates string MIDI.
fn refresh_noctave_layout(track: &mut model::Track) -> bool {
    let Some(plugin) = track.plugin.as_ref() else {
        return false;
    };
    let Some(default) = strings::noctave_default_layout(&plugin.class_id) else {
        return false;
    };
    let actual = strings::noctave_layout_from_state(&plugin.class_id, &plugin.state);
    let layout = actual.unwrap_or_else(|| {
        track
            .string_layout
            .as_ref()
            .filter(|layout| {
                layout.validate().is_ok() && layout.tuning.len() == default.tuning.len()
            })
            .cloned()
            .unwrap_or(default)
    });
    if track.string_layout.as_ref() == Some(&layout) {
        return false;
    }
    track.string_layout = Some(layout);
    true
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match cli(&args) {
        Ok(true) => return,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
        _ => {}
    }
    if args.iter().any(|s|s=="--isolated-vst") { plugins::isolation::enable(); }
    let initial = args.iter().find(|s|!matches!(s.as_str(),"--mcp"|"--isolated-vst")).map(PathBuf::from);
    let mut window_size = [1440.0, 900.0];
    #[cfg(feature = "ui-screenshot")]
    if let Ok(size) = std::env::var("DAW_SCREENSHOT_SIZE")
        && let Some((width, height)) = size.split_once('x')
        && let (Ok(width), Ok(height)) = (width.parse::<f32>(), height.parse::<f32>())
    {
        window_size = [width, height];
    }
    #[cfg(not(feature = "ui-screenshot"))]
    let _ = &mut window_size;
    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(window_size)
            .with_min_inner_size([1024.0, 640.0])
            .with_icon(noctave_lab::branding::icon()),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    if let Err(error) = graphics::configure(
        &mut options,
        std::env::var("NOCTAVE_UI_RENDERER").ok().as_deref(),
    ) {
        eprintln!("Cannot configure {} graphics: {error}", noctave_lab::branding::NAME);
        std::process::exit(1);
    }
    if let Err(e) = eframe::run_native(
        noctave_lab::branding::NAME,
        options,
        Box::new(move |cc| Ok(Box::new(App::new(cc, initial)))),
    ) {
        eprintln!("Cannot start {}: {e}", noctave_lab::branding::NAME);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slow_device_startup_leaves_the_editor_available_and_reports_failure() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        let (ready, response) = mpsc::channel();
        app.opening_audio = Some(response);
        app.poll_opening_audio();
        let track = app.ui.project.add_track(TrackKind::Audio);
        app.ui.project_changed();
        app.sync();
        assert!(app.ui.project.find_track(track).is_some());
        assert!(app.opening_audio.is_some() && app.engine.is_none());
        ready.send(Err("Device unavailable".into())).unwrap();
        app.poll_opening_audio();
        assert!(app.audio_error.as_deref().unwrap().contains("Device unavailable"));
        assert!(app.opening_audio.is_none());
        assert!(app.ui.project.find_track(track).is_some());
    }

    #[test]
    fn auto_mix_and_assistant_snapshots_are_cancelled_on_new_and_open() {
        for action in [
            SnapshotAction::AutoMix,
            SnapshotAction::AutoMixPreview(Some(1)),
            SnapshotAction::AutoMixApply(2),
            SnapshotAction::Mix,
            SnapshotAction::MixPreview(true),
            SnapshotAction::MixApply(vec![0]),
            SnapshotAction::Master(true),
            SnapshotAction::MasterPreview(Some(0), vec![0]),
            SnapshotAction::MasterApply(0, vec![0]),
        ] {
            let directory = tempfile::tempdir().unwrap();
            let mut app = offline_app(directory.path());
            let old_project = app.ui.project.id;
            app.snapshot = Some(action);
            app.ui.set_mix_pending(true);
            app.ui.set_auto_mix_pending(true);
            app.ui.set_master_pending(true);
            app.perform(UiAction::New);
            assert_ne!(app.ui.project.id, old_project);
            assert!(matches!(app.snapshot, Some(SnapshotAction::CancelledMix)));
            assert!(!app.mix_jobs.pending() && !app.auto_mix_jobs.pending());
            assert!(!app.ui.mix_pending() && !app.ui.auto_mix_pending());
            assert!(!app.ui.master_pending());
        }
        for action in [SnapshotAction::AutoMix, SnapshotAction::Mix] {
            let directory = tempfile::tempdir().unwrap();
            let path = directory.path().join("next.noctave.json");
            let next = Project::new();
            next.save(&path).unwrap();
            let mut app = offline_app(directory.path());
            app.snapshot = Some(action);
            app.ui.set_auto_mix_pending(true);
            app.load_project(&path);
            assert_eq!(app.ui.project.id, next.id);
            assert!(matches!(app.snapshot, Some(SnapshotAction::CancelledMix)));
            assert!(!app.ui.auto_mix_pending());
        }
    }

    pub(super) fn undo_project_for_test(app: &mut App) {
        let ctx = egui::Context::default();
        let modifiers = egui::Modifiers {
            ctrl: true,
            command: true,
            ..Default::default()
        };
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1440.0, 900.0),
                )),
                focused: true,
                modifiers,
                events: vec![egui::Event::Key {
                    key: egui::Key::Z,
                    physical_key: Some(egui::Key::Z),
                    pressed: true,
                    repeat: false,
                    modifiers,
                }],
                ..Default::default()
            },
            |ctx| {
                app.ui.show(ctx, &AudioView::default());
            },
        );
    }

    pub(super) fn assistant_test_frame(
        app: &mut App,
        ctx: &egui::Context,
        events: Vec<egui::Event>,
    ) -> (Vec<UiAction>, egui::FullOutput) {
        let mut actions = Vec::new();
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024.0, 640.0))),
                focused: true,
                events,
                ..Default::default()
            },
            |ctx| actions = app.ui.show(ctx, &AudioView::default()),
        );
        (actions, output)
    }

    pub(super) fn click_assistant_for_test(app: &mut App, ctx: &egui::Context, label: &str) {
        fn position(shape: &egui::Shape, clip: egui::Rect, label: &str) -> Option<egui::Pos2> {
            match shape {
                egui::Shape::Text(text) if text.galley.text() == label => {
                    let center = text.pos + text.galley.size() * 0.5;
                    clip.contains(center).then_some(center)
                }
                egui::Shape::Vec(shapes) => shapes.iter().find_map(|shape| position(shape, clip, label)),
                _ => None,
            }
        }
        assistant_test_frame(app, ctx, Vec::new());
        let (_, output) = assistant_test_frame(app, ctx, Vec::new());
        let pos = output.shapes.iter().find_map(|shape| position(&shape.shape, shape.clip_rect, label))
            .unwrap_or_else(|| panic!("Assistant control '{label}' was not visible"));
        assistant_test_frame(app, ctx, vec![egui::Event::PointerMoved(pos)]);
        let (actions, _) = assistant_test_frame(app, ctx, [true, false].into_iter().map(|pressed| {
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            }
        }).collect());
        for action in actions {
            app.perform(action);
        }
    }

    #[test]
    fn audio_sources_migrate_once_and_edits_are_independent_from_global_defaults() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        app.settings.input_processing.channel = audio::InputChannel::Mono2;
        let mut project = Project::new();
        let a = project.add_track(TrackKind::Audio);
        let b = project.add_track(TrackKind::Audio);
        project.find_track_mut(a).unwrap().audio_input = None;
        project.find_track_mut(b).unwrap().audio_input = Some(AudioInputSource::Mono1);
        let path = directory.path().join("legacy.json");
        project.save(&path).unwrap();
        app.load_project(&path);
        assert_eq!(
            app.ui.project.find_track(a).unwrap().audio_input,
            Some(AudioInputSource::Mono2)
        );
        app.perform(UiAction::SetTrackInput {
            track: b,
            source: AudioInputSource::Stereo,
        });
        assert_eq!(
            app.ui.project.find_track(a).unwrap().audio_input,
            Some(AudioInputSource::Mono2)
        );
        assert_eq!(
            app.ui.project.find_track(b).unwrap().audio_input,
            Some(AudioInputSource::Stereo)
        );
        assert_eq!(
            app.settings.input_processing.channel,
            audio::InputChannel::Mono2
        );
        undo_project_for_test(&mut app);
        assert_eq!(
            app.ui.project.find_track(b).unwrap().audio_input,
            Some(AudioInputSource::Mono1)
        );
    }

    #[test]
    fn multiple_audio_completions_commit_together_and_one_undo_removes_both() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        let a = app.ui.project.add_track(TrackKind::Audio);
        let b = app.ui.project.add_track(TrackKind::Audio);
        app.audio_recording_batch = Some(AudioRecordingBatch {
            pending: HashSet::from([a, b]),
            completed: Vec::new(),
            failures: Vec::new(),
            recording_offset_ms: 25.0,
        });
        // A completion must use the batch snapshot, not a later settings value.
        app.settings.recording_offset_ms = -50.0;
        for (index, id) in [a, b].into_iter().enumerate() {
            let path = directory.path().join(format!("take{index}.wav"));
            let mut writer = hound::WavWriter::create(
                &path,
                hound::WavSpec {
                    channels: 1,
                    sample_rate: 48000,
                    bits_per_sample: 32,
                    sample_format: hound::SampleFormat::Float,
                },
            )
            .unwrap();
            for _ in 0..480 {
                writer.write_sample((index as f32 + 1.0) * 0.1).unwrap();
            }
            writer.finalize().unwrap();
            app.finish_audio_take(
                Some(FinishedAudioTake {
                    track: id,
                    path,
                    start: 4.0,
                    frames: 480,
                }),
                id,
                None,
            );
            if index == 0 {
                assert!(app.ui.project.find_track(a).unwrap().clips.is_empty());
            }
        }
        assert!(app.audio_recording_batch.is_none());
        assert_eq!(app.ui.project.find_track(a).unwrap().clips.len(), 1);
        assert_eq!(app.ui.project.find_track(b).unwrap().clips.len(), 1);
        for id in [a, b] {
            assert!(
                (app.ui.project.find_track(id).unwrap().clips[0].start_beat - 3.95).abs() < 1e-9
            );
        }
        undo_project_for_test(&mut app);
        assert!(app.ui.project.find_track(a).unwrap().clips.is_empty());
        assert!(app.ui.project.find_track(b).unwrap().clips.is_empty());
    }

    #[test]
    fn recording_offset_is_persisted_validated_and_locked_for_pending_audio() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        app.runtime_root = directory.path().to_owned();
        app.perform(UiAction::SetRecordingOffset(12.5));
        assert_eq!(app.settings.recording_offset_ms, 12.5);
        let settings_path = app.config_path("audio-settings.json");
        let bytes = std::fs::read(&settings_path).unwrap();
        let saved: AudioSettings = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(saved.recording_offset_ms, 12.5);
        app.perform(UiAction::SetRecordingOffset(f64::NAN));
        assert_eq!(app.settings.recording_offset_ms, 12.5);
        app.audio_recording_batch = Some(AudioRecordingBatch {
            pending: HashSet::from([Uuid::new_v4()]),
            completed: Vec::new(),
            failures: Vec::new(),
            recording_offset_ms: 12.5,
        });
        app.perform(UiAction::SetRecordingOffset(-20.0));
        assert_eq!(app.settings.recording_offset_ms, 12.5);
        assert_eq!(std::fs::read(settings_path).unwrap(), bytes);
    }

    #[test]
    fn loopback_measurement_auto_applies_valid_offset_and_preserves_on_error() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        app.runtime_root = directory.path().to_owned();
        let request = Uuid::new_v4();
        app.loopback_request = Some((request, app.settings.clone()));

        app.apply_loopback_measurement(request, Ok(
            noctave_lab::recording_timing::LoopbackMeasurement {
                total_round_trip_ms: 21.4,
                recommended_offset_ms: 14.2,
                peak_correlation: 0.96,
                snr_db: 28.0,
                channel_label: "Input L",
                sample_rate: 48_000,
            },
        ));
        assert!(app.loopback_request.is_none());
        assert_eq!(app.settings.recording_offset_ms, 14.2);
        let saved: AudioSettings = serde_json::from_slice(
            &std::fs::read(app.config_path("audio-settings.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(saved.recording_offset_ms, 14.2);
        assert!(matches!(app.loopback_result, Some(Ok(_))));

        // Failed loopback test must leave the calibrated offset intact.
        let request = Uuid::new_v4();
        app.loopback_request = Some((request, app.settings.clone()));
        app.apply_loopback_measurement(request, Err("No loopback signal detected".into()));
        assert!(app.loopback_request.is_none());
        assert_eq!(app.settings.recording_offset_ms, 14.2);
        assert!(matches!(app.loopback_result, Some(Err(_))));
    }

    #[test]
    fn cancelled_or_replaced_loopback_result_cannot_overwrite_settings() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = offline_app(dir.path());
        app.runtime_root = dir.path().to_owned();
        let old = Uuid::new_v4();
        app.loopback_request = Some((old, app.settings.clone()));
        app.perform(UiAction::CancelLoopbackTest);
        let current = Uuid::new_v4();
        app.loopback_request = Some((current, app.settings.clone()));
        let result = noctave_lab::recording_timing::LoopbackMeasurement {
            total_round_trip_ms: 18.0, recommended_offset_ms: 14.0, peak_correlation: 0.99,
            snr_db: 30.0, channel_label: "Input L", sample_rate: 48000,
        };
        let old_offset = app.settings.recording_offset_ms;
        app.apply_loopback_measurement(old, Ok(result.clone()));
        assert_eq!(app.loopback_request.as_ref().unwrap().0, current);
        app.settings.output_device = Some("Different device".into());
        app.apply_loopback_measurement(current, Ok(result));
        assert_eq!(app.settings.recording_offset_ms, old_offset);
        assert!(!app.config_path("audio-settings.json").exists());
    }

    #[test]
    fn automatic_recording_preference_preserves_racks_and_locks_pending_take() {
        use noctave_lab::effects::{AudioEffect, EffectKind};
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        app.runtime_root = directory.path().to_owned();
        let track = app.ui.project.add_track(TrackKind::Audio);
        app.ui.project.find_track_mut(track).unwrap().armed = true;
        app.ui
            .project
            .find_track_mut(track)
            .unwrap()
            .effects
            .push(AudioEffect::new(EffectKind::PitchShift));
        let original = serde_json::to_value(&app.ui.project).unwrap();
        for enabled in [true, false, true] {
            app.perform(UiAction::SetAutoLowLatencyRecording(enabled));
            assert_eq!(app.settings.auto_low_latency_recording, enabled);
            assert!(app.sync_needed);
            assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), original);
            let saved: AudioSettings = serde_json::from_slice(
                &std::fs::read(app.config_path("audio-settings.json")).unwrap(),
            )
            .unwrap();
            assert_eq!(saved.auto_low_latency_recording, enabled);
        }
        let saved = std::fs::read(app.config_path("audio-settings.json")).unwrap();
        app.audio_recording_batch = Some(AudioRecordingBatch {
            pending: HashSet::from([track]),
            completed: Vec::new(),
            failures: Vec::new(),
            recording_offset_ms: 0.0,
        });
        app.perform(UiAction::SetAutoLowLatencyRecording(false));
        assert!(app.settings.auto_low_latency_recording);
        assert!(app.message.contains("Finish recording"));
        assert_eq!(
            std::fs::read(app.config_path("audio-settings.json")).unwrap(),
            saved
        );
        app.audio_recording_batch = None;
        app.takes.insert(track, take(track, 0.0));
        app.perform(UiAction::SetAutoLowLatencyRecording(false));
        assert!(app.settings.auto_low_latency_recording);
        assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), original);
    }

    #[test]
    fn driver_restart_polls_an_unresponsive_worker_without_waiting_or_restarting_the_deadline() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        let (_sender, receiver) = crossbeam_channel::bounded(1);
        let started = Instant::now();
        app.audio_restart = Some(CloseRequest {
            started,
            barrier: Some(receiver),
        });
        for _ in 0..20 {
            app.advance_audio_restart(true);
            assert_eq!(app.audio_restart.as_ref().unwrap().started, started);
        }
        assert!(started.elapsed() < Duration::from_millis(100));
        app.audio_restart.as_mut().unwrap().started = Instant::now() - Duration::from_secs(3);
        app.advance_audio_restart(true);
        assert!(app.audio_restart.is_none());
        assert!(app.message.contains("Apply audio settings"));
    }

    #[test]
    fn controller_receipt_timestamp_crosses_tempo_step_in_elapsed_seconds() {
        use noctave_lab::tempo::{TempoCurve, TempoPoint};
        let now = Instant::now();
        let mut project = Project::new();
        project
            .set_tempo_map(vec![TempoPoint::new(4.0, 60.0, TempoCurve::Step)])
            .unwrap();
        let mut captured = take(Uuid::new_v4(), 0.0);
        captured.started_at = now - Duration::from_secs(3);
        // At beat4.1:100ms after the step; a note200ms old occurred atbeat3.8.
        let beat = captured
            .beat_at(4.1, &project, Some(now - Duration::from_millis(200)), now)
            .unwrap();
        assert!((beat - 3.8).abs() < 1e-9);
    }

    pub(super) fn offline_app(directory: &Path) -> App {
        App {
            ui: DawUi::new(),
            engine: None,
            settings: AudioSettings::default(),
            tuner_settings: TunerSettings::default(),
            performance: ProcessMonitor::new(),
            playback_start: 0.0,
            runtime_root: std::env::current_dir().unwrap(),
            signature_tone_path: directory.join(noctave_lab::guitar_tones::SIGNATURE_FILE),
            directory: directory.to_owned(),
            inputs: Vec::new(),
            outputs: Vec::new(),
            audio_browser_backend: AudioBackend::System,
            asio_panel_device: None,
            opening_audio: None,
            audio_restart: None,
            audio_error: None,
            audio_restart_attempts: 0,
            audio_restart_last: None,
            browser_plugins: Default::default(),
            plugins: Vec::new(),
            parameters: Vec::new(),
            instrument_outputs: HashMap::new(),
            parameter_track: None,
            last_instrument_edit: None,
            effect_controls: effect_app::EffectRuntime::default(),
            jobs: Vec::new(),
            render_cancellations: Vec::new(),
            scan_running: false,
            export_running: false,
            message: String::new(),
            export_cancellation: None,
            export_progress: None,
            midi: None,
            midi_ports: Vec::new(),
            midi_selected: None,
            sustained: HashSet::new(),
            live_midi_controls: HashMap::new(),
            deferred: HashMap::new(),
            live_notes: LiveNotes::default(),
            takes: HashMap::new(),
            pending_recording: None,
            audio_recording_batch: None,
            saved_loop: None,
            loopback_request: None,
            loopback_result: None,
            snapshot: None,
            after_save: None,
            last_autosave: Instant::now(),
            last_parameters: Instant::now(),
            sync_needed: false,
            closing: false,
            close_request: None,
            close_prompt: false,
            close_check_pending: false,
            close_check_started: None,
            close_after_save: false,
            close_recovery_error: None,
            pending_editors: HashMap::new(),
            midi_preferences: MidiPreferences::default(),
            last_midi_discovery: Instant::now(),
            metronome: false,
            note_routes: HashMap::new(),
            string_midi_focus: None,
            last_midi_drops: 0,
            last_snapshot_error: None,
            idea_preview: None,
            library_render: None,
            reference_jobs: AnalysisJobs::default(),
            tempo_fit_jobs: AnalysisJobs::default(),
            tempo_detection_jobs: AnalysisJobs::default(),
            analysis_jobs: AnalysisJobs::default(),
            harmony_jobs: AnalysisJobs::default(),
            bass_jobs: AnalysisJobs::default(),
            mix_jobs: AnalysisJobs::default(),
            auto_mix_jobs: AnalysisJobs::default(),
            master_jobs: AnalysisJobs::default(),
            applied_master: None,
            applied_mix: None,
            rhythm_jobs: AnalysisJobs::default(),
            separation: separation_app::SeparationRuntime::default(),
            transcription: transcription_app::TranscriptionRuntime::default(),
            rhythm_preview_checkpoint: None,
            cache_runtime: cache_app::CacheRuntime::default(),
            remote: None,
            freezing: HashSet::new(),
            #[cfg(feature = "ui-screenshot")]
            screenshot_frames: 0,
        }
    }

    #[test]
    fn tuner_preferences_preserve_project_transport_and_audio_routing_and_start_disabled() {
        use noctave_lab::{
            effects::{AudioEffect, EffectKind},
            tuner::TunerSource,
        };
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        app.runtime_root = directory.path().to_owned();
        let track = app.ui.project.add_track(TrackKind::Audio);
        let input = app.ui.project.find_track_mut(track).unwrap();
        input.audio_input = Some(AudioInputSource::Mono2);
        input.armed = true;
        input.monitor = true;
        input.effects.push(AudioEffect::new(EffectKind::PitchShift));
        app.playback_start = 8.0;
        app.sync_needed = false;
        let before = serde_json::to_value(&app.ui.project).unwrap();
        let audio = serde_json::to_value(&app.settings).unwrap();
        app.perform(UiAction::SetTunerSettings(TunerSettings {
            enabled: true,
            source: TunerSource::Input2,
            reference_hz: 432.0,
            preset: noctave_lab::tuner::TunerPreset::Bass5DropA,
        }));
        assert!(app.tuner_settings.enabled);
        assert_eq!(app.tuner_settings.source, TunerSource::Input2);
        assert_eq!(app.tuner_settings.reference_hz, 432.0);
        assert_eq!(app.tuner_settings.preset, noctave_lab::tuner::TunerPreset::Bass5DropA);
        assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), before);
        assert_eq!(serde_json::to_value(&app.settings).unwrap(), audio);
        assert_eq!(app.playback_start, 8.0);
        assert!(!app.sync_needed);
        let restarted = load_tuner_settings(&app.config_path("tuner-settings.json"));
        assert!(!restarted.enabled);
        assert_eq!(restarted.source, TunerSource::Input2);
        assert_eq!(restarted.reference_hz, 432.0);
        app.perform(UiAction::SetTunerSettings(TunerSettings {
            enabled: false,
            reference_hz: 900.0,
            ..app.tuner_settings
        }));
        assert_eq!(app.tuner_settings.reference_hz, 480.0);
        assert!(!app.tuner_settings.enabled);
        assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), before);
    }

    #[test]
    fn missing_or_invalid_tuner_preferences_use_safe_defaults() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("tuner-settings.json");
        assert_eq!(load_tuner_settings(&path), TunerSettings::default());
        std::fs::write(&path, b"{not valid JSON}").unwrap();
        assert_eq!(load_tuner_settings(&path), TunerSettings::default());
        let stored = TunerSettings {
            enabled: true,
            reference_hz: 1.0,
            ..TunerSettings::default()
        };
        std::fs::write(&path, serde_json::to_vec(&stored).unwrap()).unwrap();
        let restored = load_tuner_settings(&path);
        assert!(!restored.enabled);
        assert_eq!(restored.reference_hz, 400.0);
    }
    pub(super) fn event(message: MidiMessage) -> midi_io::MidiEvent {
        midi_io::MidiEvent {
            timestamp_micros: 0,
            received_at: Instant::now(),
            message,
        }
    }
    pub(super) fn take(track: Uuid, start: f64) -> MidiTake {
        MidiTake {
            track,
            start,
            notes: Vec::new(),
            controls: Vec::new(),
            active: HashMap::new(),
            positions: HashMap::new(),
            started_at: Instant::now(),
            original_cache: None,
        }
    }

    fn instrument(class_id: &str, name: &str) -> model::PluginRef {
        model::PluginRef {
            path: format!("{name}.vst3"),
            class_id: class_id.into(),
            name: name.into(),
            state: Vec::new(),
            parameters: Default::default(),
        }
    }

    #[test]
    fn instrument_failure_clears_only_its_pending_editor_and_preserves_the_project() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        let first = app.ui.project.add_track(TrackKind::Midi);
        let second = app.ui.project.add_track(TrackKind::Midi);
        let plugin = instrument("BBC", "BBC Symphony Orchestra");
        app.assign_instrument(first, plugin.clone());
        app.assign_instrument(second, plugin.clone());
        let before = serde_json::to_vec(&app.ui.project).unwrap();
        app.instrument_failed(
            second,
            plugin.path,
            plugin.class_id,
            "Initialization failed".into(),
        );
        assert!(app.pending_editors.contains_key(&first));
        assert!(!app.pending_editors.contains_key(&second));
        assert!(app.message.contains("Initialization failed"));
        assert_eq!(serde_json::to_vec(&app.ui.project).unwrap(), before);
    }

    #[test]
    fn chord_map_actions_leave_project_transport_and_audio_preferences_unchanged() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        let track = app.ui.project.add_track(TrackKind::Midi);
        app.ui
            .project
            .find_track_mut(track)
            .unwrap()
            .clips
            .push(Clip::midi(
                "Existing music",
                4.0,
                8.0,
                vec![Note {
                    pitch: 48,
                    velocity: 0.6,
                    start_beat: 0.2,
                    length_beats: 1.3,
                    string_position: None,
                }],
            ));
        app.playback_start = 4.5;
        app.sync_needed = false;
        let project = serde_json::to_vec(&app.ui.project).unwrap();
        let settings = serde_json::to_vec(&app.settings).unwrap();
        app.perform(UiAction::PreviewChordMap {
            chords: vec![vec![60, 64, 67]],
        });
        assert!(app.message.contains("Audio settings"));
        app.perform(UiAction::StopChordMap);
        assert_eq!(serde_json::to_vec(&app.ui.project).unwrap(), project);
        assert_eq!(serde_json::to_vec(&app.settings).unwrap(), settings);
        assert_eq!(app.playback_start, 4.5);
        assert!(!app.sync_needed);
        assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 0);
    }

    #[test]
    fn chord_map_export_guard_refuses_audition_without_changing_existing_music() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        app.export_running = true;
        let project = serde_json::to_vec(&app.ui.project).unwrap();
        app.perform(UiAction::PreviewChordMap {
            chords: vec![vec![60, 64, 67]],
        });
        assert!(app.message.contains("Finish recording or export"));
        assert_eq!(serde_json::to_vec(&app.ui.project).unwrap(), project);
    }

    #[test]
    fn stale_instrument_failure_does_not_clear_a_replacement_or_its_message() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        let track = app.ui.project.add_track(TrackKind::Midi);
        let old = instrument("BBC", "BBC Symphony Orchestra");
        app.assign_instrument(track, old.clone());
        app.assign_instrument(track, instrument("Other", "Other instrument"));
        let before = serde_json::to_vec(&app.ui.project).unwrap();
        let message = app.message.clone();
        app.instrument_failed(
            track,
            old.path,
            old.class_id,
            "Obsolete initialization failed".into(),
        );
        assert!(app.pending_editors.contains_key(&track));
        assert_eq!(app.message, message);
        assert_eq!(serde_json::to_vec(&app.ui.project).unwrap(), before);
    }

    #[test]
    fn native_drums_assignment_preserves_source_and_one_undo_restores_synth() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        app.perform(UiAction::LoadNativeSynth {
            track: None,
            settings: Default::default(),
        });
        let id = app.ui.project.tracks[0].id;
        app.ui
            .project
            .find_track_mut(id)
            .unwrap()
            .clips
            .push(Clip::midi(
                "Original MIDI",
                0.0,
                4.0,
                vec![Note {
                    pitch: 36,
                    velocity: 0.8,
                    start_beat: 0.0,
                    length_beats: 0.2,
                    string_position: None,
                }],
            ));
        let before = serde_json::to_vec(&app.ui.project).unwrap();
        let clips = serde_json::to_vec(&app.ui.project.find_track(id).unwrap().clips).unwrap();
        app.perform(UiAction::LoadNativeDrums {
            track: Some(id),
            settings: noctave_lab::drums::DrumPreset::ModernMetal
                .settings()
                .into(),
        });
        assert_eq!(app.ui.project.tracks.len(), 1);
        let track = app.ui.project.find_track(id).unwrap();
        assert_eq!(track.instrument_name(), Some("Noctave Drums"));
        assert!(track.plugin.is_none() && track.armed && track.monitor);
        assert_eq!(serde_json::to_vec(&track.clips).unwrap(), clips);
        app.ui.project.validate().unwrap();
        undo_project_for_test(&mut app);
        assert_eq!(serde_json::to_vec(&app.ui.project).unwrap(), before);
    }

    #[test]
    fn native_drums_pad_pairs_release_and_invalid_load_is_atomic() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        app.perform(UiAction::LoadNativeDrums {
            track: None,
            settings: Default::default(),
        });
        let id = app.ui.project.tracks[0].id;
        let original = serde_json::to_vec(&app.ui.project).unwrap();
        app.perform(UiAction::AuditionDrum {
            track: id,
            note: 38,
            velocity: 0.7,
        });
        assert!(app.live_notes.held.is_empty());
        assert_eq!(serde_json::to_vec(&app.ui.project).unwrap(), original);
        let invalid = noctave_lab::drums::DrumSettings {
            room_mix: f32::NAN,
            ..Default::default()
        };
        app.perform(UiAction::LoadNativeDrums {
            track: Some(id),
            settings: invalid.into(),
        });
        assert_eq!(serde_json::to_vec(&app.ui.project).unwrap(), original);
        app.perform(UiAction::UnloadPlugin { track: id });
        assert!(!app.ui.project.find_track(id).unwrap().has_instrument());
    }

    #[test]
    fn native_synth_assignment_replaces_sound_preserves_notes_and_undo_restores_vst() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        let id = app.ui.project.add_track(TrackKind::Midi);
        app.ui.project.find_track_mut(id).unwrap().plugin =
            Some(instrument(strings::NOCTAVE_BASS_CLASS, "Bass"));
        app.ui
            .project
            .find_track_mut(id)
            .unwrap()
            .clips
            .push(Clip::midi(
                "Original",
                0.0,
                4.0,
                vec![Note {
                    pitch: 43,
                    velocity: 0.8,
                    start_beat: 0.0,
                    length_beats: 1.0,
                    string_position: None,
                }],
            ));
        let before = serde_json::to_vec(&app.ui.project).unwrap();
        let notes = serde_json::to_vec(&app.ui.project.find_track(id).unwrap().clips).unwrap();
        app.perform(UiAction::LoadNativeSynth {
            track: Some(id),
            settings: noctave_lab::synth::SynthPreset::CleanBass.settings(),
        });
        let track = app.ui.project.find_track(id).unwrap();
        assert!(track.plugin.is_none());
        assert!(track.native_instrument.is_some());
        assert!(track.armed && track.monitor);
        assert_eq!(serde_json::to_vec(&track.clips).unwrap(), notes);
        assert!(app.pending_editors.is_empty());
        app.ui.project.validate().unwrap();
        undo_project_for_test(&mut app);
        assert_eq!(serde_json::to_vec(&app.ui.project).unwrap(), before);
    }

    #[test]
    fn native_synth_new_track_unload_and_external_replacement_are_exclusive() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        app.perform(UiAction::LoadNativeSynth {
            track: None,
            settings: noctave_lab::synth::SynthSettings::default(),
        });
        assert_eq!(app.ui.project.tracks.len(), 1);
        let id = app.ui.project.tracks[0].id;
        assert_eq!(
            app.ui.project.tracks[0].instrument_name(),
            Some("Noctave Synth")
        );
        app.assign_instrument(id, instrument(strings::NOCTAVE_BASS_CLASS, "Bass"));
        assert!(app.ui.project.tracks[0].native_instrument.is_none());
        app.ui.project.validate().unwrap();
        app.perform(UiAction::LoadNativeSynth {
            track: Some(id),
            settings: noctave_lab::synth::SynthSettings::default(),
        });
        app.perform(UiAction::UnloadPlugin { track: id });
        assert!(!app.ui.project.find_track(id).unwrap().has_instrument());
        app.ui.project.validate().unwrap();
    }

    #[test]
    fn noctave_assignment_selects_verified_bass_and_guitar_string_counts() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        let id = app.ui.project.add_track(TrackKind::Midi);
        app.assign_instrument(id, instrument(strings::NOCTAVE_BASS_CLASS, "Noctave Bass"));
        assert_eq!(
            app.ui.project.tracks[0]
                .string_layout
                .as_ref()
                .unwrap()
                .tuning,
            vec![23, 28, 33, 38, 43]
        );
        assert!(app.ui.project.tracks[0].armed && app.ui.project.tracks[0].monitor);
        app.assign_instrument(
            id,
            instrument(strings::NOCTAVE_GUITAR_CLASS, "Noctave Guitar"),
        );
        assert_eq!(
            app.ui.project.tracks[0]
                .string_layout
                .as_ref()
                .unwrap()
                .tuning,
            vec![31, 38, 43, 48, 53, 57, 62]
        );
        app.assign_instrument(
            id,
            instrument("56535453616E746262632073796D7068", "BBC Symphony Orchestra"),
        );
        assert!(app.ui.project.tracks[0].string_layout.is_none());
    }

    #[test]
    fn noctave_project_restore_reads_actual_plugin_tuning_and_preserves_pitches() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("Noctave session.noctave.json");
        let mut project = Project::new();
        let id = project.add_track(TrackKind::Midi);
        let target = project.find_track_mut(id).unwrap();
        let mut plugin = instrument(strings::NOCTAVE_BASS_CLASS, "Noctave Bass");
        plugin.state = serde_json::to_vec(&serde_json::json!({
            "version":"0.1.2", "params":{}, "fields":{
                "bass-session-v1":serde_json::json!({"version":1,"tuning":[21,26,31,36,41]}).to_string()
            }
        })).unwrap();
        target.plugin = Some(plugin);
        target.clips.push(Clip::midi(
            "Original notes",
            0.0,
            4.0,
            vec![Note {
                pitch: 33,
                start_beat: 0.0,
                length_beats: 1.0,
                velocity: 0.47,
                string_position: None,
            }],
        ));
        let original = target.clips[0].effective_notes();
        project.save(&path).unwrap();
        let mut app = offline_app(directory.path());
        app.load_project(&path);
        assert_eq!(
            app.ui.project.tracks[0]
                .string_layout
                .as_ref()
                .unwrap()
                .tuning,
            vec![21, 26, 31, 36, 41]
        );
        assert_eq!(
            app.ui.project.tracks[0].clips[0].effective_notes(),
            original
        );
        assert!(!app.ui.dirty);
    }

    #[test]
    fn unknown_instruments_are_not_inferred_from_their_display_name() {
        let mut track = model::Track::new(TrackKind::Midi);
        track.plugin = Some(instrument(
            "00000000000000000000000000000000",
            "Noctave Bass",
        ));
        assert!(!refresh_noctave_layout(&mut track));
        assert!(track.string_layout.is_none());
        track.plugin = Some(instrument(
            strings::NOCTAVE_BASS_CLASS,
            "Renamed instrument",
        ));
        assert!(refresh_noctave_layout(&mut track));
        assert!(!refresh_noctave_layout(&mut track));
    }

    #[test]
    fn midi_take_preserves_overlaps_retriggers_and_held_note_end() {
        let mut take = take(Uuid::new_v4(), 8.0);
        take.capture(60, 0.8, true, 8.25);
        take.capture(64, 0.7, true, 8.5);
        take.capture(60, 0.6, true, 9.0);
        take.capture(64, 0.0, false, 9.25);
        take.finish(10.0);
        assert!(take.active.is_empty());
        assert_eq!(take.notes.len(), 3);
        assert_eq!(
            (
                take.notes[0].pitch,
                take.notes[0].start_beat,
                take.notes[0].length_beats
            ),
            (60, 0.25, 0.75)
        );
        assert_eq!(
            (
                take.notes[1].pitch,
                take.notes[1].start_beat,
                take.notes[1].length_beats
            ),
            (64, 0.5, 0.75)
        );
        assert_eq!(
            (
                take.notes[2].pitch,
                take.notes[2].start_beat,
                take.notes[2].length_beats
            ),
            (60, 1.0, 1.0)
        );
    }
    #[test]
    fn controller_captures_every_armed_track_and_undo_restores_all_old_takes_together() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        let a = app.ui.project.add_track(TrackKind::Midi);
        let b = app.ui.project.add_track(TrackKind::Midi);
        let unarmed = app.ui.project.add_track(TrackKind::Midi);
        for id in [a, b] {
            let track = app.ui.project.find_track_mut(id).unwrap();
            track.armed = true;
            track.clips.push(Clip::midi(
                "Previous long take",
                0.0,
                8.0,
                vec![Note {
                    string_position: None,
                    pitch: 48,
                    start_beat: 0.0,
                    length_beats: 8.0,
                    velocity: 0.7,
                }],
            ));
            app.takes.insert(id, take(id, 0.0));
        }
        app.ui.selected_track = Some(a);
        assert_eq!(app.midi_recording_targets(), vec![a, b]);
        let before = serde_json::to_string(&app.ui.project).unwrap();
        app.route_midi_events(vec![event(MidiMessage::NoteOn {
            channel: 0,
            pitch: 67,
            velocity: 0.34,
        })]);
        assert_eq!(app.takes[&a].preview(1.0).held_notes, vec![67]);
        assert_eq!(app.takes[&b].preview(1.0).held_notes, vec![67]);
        app.route_midi_events(vec![event(MidiMessage::NoteOff {
            channel: 0,
            pitch: 67,
        })]);
        app.stop_recording();
        assert!(app.takes.is_empty());
        for id in [a, b] {
            let track = app.ui.project.find_track(id).unwrap();
            assert_eq!(track.clips.len(), 1);
            assert!(track.clips[0].length_beats < 8.0);
            let notes = track.clips[0].effective_notes();
            assert_eq!((notes[0].pitch, notes[0].velocity), (67, 0.34));
        }
        assert!(app.ui.project.find_track(unarmed).unwrap().clips.is_empty());
        let ctx = egui::Context::default();
        let modifiers = egui::Modifiers {
            ctrl: true,
            command: true,
            ..Default::default()
        };
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1366.0, 768.0),
                )),
                events: vec![egui::Event::Key {
                    key: egui::Key::Z,
                    physical_key: Some(egui::Key::Z),
                    pressed: true,
                    repeat: false,
                    modifiers,
                }],
                modifiers,
                ..Default::default()
            },
            |ctx| {
                app.ui.show(ctx, &AudioView::default());
            },
        );
        assert_eq!(serde_json::to_string(&app.ui.project).unwrap(), before);
    }

    #[test]
    fn empty_replacement_capture_preserves_old_take_and_its_freeze_cache() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        let id = app.ui.project.add_track(TrackKind::Midi);
        let track = app.ui.project.find_track_mut(id).unwrap();
        track.clips.push(Clip::midi("Original", 0.0, 8.0, vec![]));
        let cache = TrackRenderCache {
            path: "cache.wav".into(),
            signature: model::render_signature(track, 120.0, [4, 4]),
            length_beats: 10.0,
            storage: crate::cache::CacheStorage::Persistent,
        };
        track.render_cache = Some(cache.clone());
        let original = serde_json::to_string(&app.ui.project).unwrap();
        app.ui.project.find_track_mut(id).unwrap().render_cache = None;
        let mut empty = take(id, 0.0);
        empty.original_cache = Some(cache);
        app.takes.insert(id, empty);
        app.stop_recording();
        assert_eq!(serde_json::to_string(&app.ui.project).unwrap(), original);
        assert!(!app.ui.dirty);
    }
    #[test]
    fn undo_midi_recording_preserves_original_loop_region() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        let id = app.ui.project.add_track(TrackKind::Midi);
        let original_loop = [2.0, 6.0];
        app.saved_loop = Some(original_loop);
        app.ui.project.loop_region = None;
        let mut recorded = take(id, 0.0);
        recorded.capture(60, 0.8, true, 0.0);
        app.takes.insert(recorded.track, recorded);
        app.stop_recording();
        assert_eq!(app.ui.project.loop_region, Some(original_loop));
        assert_eq!(app.ui.project.find_track(id).unwrap().clips.len(), 1);
        let ctx = egui::Context::default();
        let modifiers = egui::Modifiers {
            ctrl: true,
            command: true,
            ..Default::default()
        };
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1366.0, 768.0),
                )),
                events: vec![egui::Event::Key {
                    key: egui::Key::Z,
                    physical_key: Some(egui::Key::Z),
                    pressed: true,
                    repeat: false,
                    modifiers,
                }],
                modifiers,
                ..Default::default()
            },
            |ctx| {
                app.ui.show(ctx, &AudioView::default());
            },
        );
        assert!(app.ui.project.find_track(id).unwrap().clips.is_empty());
        assert_eq!(app.ui.project.loop_region, Some(original_loop));
    }
    #[test]
    fn batched_controller_events_keep_receipt_timing_and_ignore_pre_take_input() {
        let now = Instant::now();
        let mut recorded = take(Uuid::new_v4(), 8.0);
        recorded.started_at = now - Duration::from_secs(1);
        assert!(
            recorded
                .beat_at(
                    10.0,
                    &Project::new(),
                    Some(now - Duration::from_secs(2)),
                    now
                )
                .is_none()
        );
        let on = recorded
            .beat_at(
                10.0,
                &Project::new(),
                Some(now - Duration::from_millis(40)),
                now,
            )
            .unwrap();
        let off = recorded
            .beat_at(
                10.0,
                &Project::new(),
                Some(now - Duration::from_millis(10)),
                now,
            )
            .unwrap();
        recorded.capture(60, 0.8, true, on);
        recorded.capture(60, 0.0, false, off);
        assert!((recorded.notes[0].start_beat - 1.92).abs() < 1e-9);
        assert!((recorded.notes[0].length_beats - 0.06).abs() < 1e-9);
    }
    #[test]
    fn midi_note_off_returns_to_original_track_and_sustain_is_channel_scoped() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        let original = app.ui.project.add_track(TrackKind::Midi);
        let other = app.ui.project.add_track(TrackKind::Midi);
        app.ui.selected_track = Some(original);
        app.takes.insert(original, take(original, 0.0));
        app.route_midi_events(vec![
            event(MidiMessage::NoteOn {
                channel: 0,
                pitch: 60,
                velocity: 0.8,
            }),
            event(MidiMessage::ControlChange {
                channel: 0,
                controller: 64,
                value: 127,
            }),
        ]);
        app.ui.selected_track = Some(other);
        app.route_midi_events(vec![event(MidiMessage::NoteOff {
            channel: 0,
            pitch: 60,
        })]);
        assert!(app.takes.values().next().unwrap().active.contains_key(&60));
        assert!(app.deferred.contains_key(&(original, 0, 60)));
        app.route_midi_events(vec![event(MidiMessage::ControlChange {
            channel: 1,
            controller: 64,
            value: 0,
        })]);
        assert!(app.takes.values().next().unwrap().active.contains_key(&60));
        app.route_midi_events(vec![event(MidiMessage::ControlChange {
            channel: 0,
            controller: 64,
            value: 0,
        })]);
        assert!(app.takes.values().next().unwrap().active.is_empty());
        assert_eq!(app.takes.values().next().unwrap().notes.len(), 1);
        assert!(app.deferred.is_empty());
    }
    #[test]
    fn controller_all_notes_off_finishes_recorded_notes() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        let id = app.ui.project.add_track(TrackKind::Midi);
        app.ui.selected_track = Some(id);
        app.takes.insert(id, take(id, 0.0));
        app.route_midi_events(vec![
            event(MidiMessage::NoteOn {
                channel: 0,
                pitch: 60,
                velocity: 0.8,
            }),
            event(MidiMessage::ControlChange {
                channel: 0,
                controller: 123,
                value: 0,
            }),
        ]);
        assert!(app.takes.values().next().unwrap().active.is_empty());
        assert_eq!(app.takes.values().next().unwrap().notes.len(), 1);
        assert!(app.note_routes.is_empty());
    }
    #[test]
    fn realtime_take_grows_held_notes_without_committing_or_changing_velocities() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        let id = app.ui.project.add_track(TrackKind::Midi);
        let mut recorded = take(id, 8.0);
        recorded.capture(60, 0.41, true, 8.25);
        recorded.capture(60, 0.0, false, 8.75);
        recorded.capture(64, 0.67, true, 9.0);
        app.takes.insert(recorded.track, recorded);
        let before = serde_json::to_string(&app.ui.project).unwrap();
        let first = app.takes.values().next().unwrap().preview(10.0);
        let later = app.takes.values().next().unwrap().preview(12.0);
        assert_eq!(first.track, id);
        assert_eq!(first.start_beat, 8.0);
        assert_eq!(first.length_beats, 2.0);
        assert_eq!(first.notes.len(), 2);
        assert_eq!(first.notes[0].velocity, 0.41);
        assert_eq!(first.notes[0].length_beats, 0.5);
        assert_eq!(first.notes[1].velocity, 0.67);
        assert_eq!(first.notes[1].length_beats, 1.0);
        assert_eq!(later.notes[1].length_beats, 3.0);
        assert_eq!(later.length_beats, 4.0);
        assert_eq!(later.held_notes, vec![64]);
        assert_eq!(app.takes.values().next().unwrap().notes.len(), 1);
        assert_eq!(app.takes.values().next().unwrap().active.len(), 1);
        assert_eq!(serde_json::to_string(&app.ui.project).unwrap(), before);
        assert!(!app.ui.dirty);
        app.stop_recording();
        assert!(app.takes.is_empty());
        assert_eq!(app.ui.project.find_track(id).unwrap().clips.len(), 1);
    }
    #[test]
    fn empty_realtime_take_still_has_a_growing_clip_boundary() {
        let recorded = take(Uuid::new_v4(), 4.0);
        assert_eq!(recorded.preview(4.0).length_beats, 0.25);
        let preview = recorded.preview(7.5);
        assert_eq!(preview.length_beats, 3.5);
        assert!(preview.notes.is_empty());
        assert!(preview.held_notes.is_empty());
    }
    #[test]
    fn physical_key_highlights_follow_channel_refs_and_sustain_releases() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        let id = app.ui.project.add_track(TrackKind::Midi);
        app.ui.selected_track = Some(id);
        for channel in [0, 1] {
            app.route_midi_events(vec![event(MidiMessage::NoteOn {
                channel,
                pitch: 60,
                velocity: 0.35,
            })]);
        }
        assert_eq!(app.live_notes.pitches(), vec![(id, 60)]);
        app.route_midi_events(vec![
            event(MidiMessage::NoteOff {
                channel: 0,
                pitch: 60,
            }),
            event(MidiMessage::ControlChange {
                channel: 1,
                controller: 64,
                value: 127,
            }),
            event(MidiMessage::NoteOff {
                channel: 1,
                pitch: 60,
            }),
            event(MidiMessage::ControlChange {
                channel: 0,
                controller: 64,
                value: 0,
            }),
        ]);
        assert_eq!(app.live_notes.pitches(), vec![(id, 60)]);
        app.route_midi_events(vec![event(MidiMessage::ControlChange {
            channel: 1,
            controller: 64,
            value: 0,
        })]);
        assert!(app.live_notes.pitches().is_empty());
        assert!(app.note_routes.is_empty());
        assert!(app.deferred.is_empty());
    }
    #[test]
    fn retriggered_controller_note_keeps_preview_until_last_matching_release() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        let id = app.ui.project.add_track(TrackKind::Midi);
        app.ui.selected_track = Some(id);
        app.takes.insert(id, take(id, 0.0));
        app.route_midi_events(vec![
            event(MidiMessage::NoteOn {
                channel: 0,
                pitch: 60,
                velocity: 0.25,
            }),
            event(MidiMessage::NoteOn {
                channel: 0,
                pitch: 60,
                velocity: 0.45,
            }),
            event(MidiMessage::NoteOff {
                channel: 0,
                pitch: 60,
            }),
        ]);
        let preview = app.takes.values().next().unwrap().preview(1.0);
        assert_eq!(preview.held_notes, vec![60]);
        assert_eq!(preview.notes.len(), 2);
        assert_eq!(preview.notes[0].velocity, 0.25);
        assert_eq!(preview.notes[1].velocity, 0.45);
        assert_eq!(app.live_notes.pitches(), vec![(id, 60)]);
        app.route_midi_events(vec![event(MidiMessage::NoteOff {
            channel: 0,
            pitch: 60,
        })]);
        assert!(app.takes.values().next().unwrap().active.is_empty());
        assert!(app.live_notes.pitches().is_empty());
    }
    #[test]
    fn channel_all_notes_off_and_panic_keep_ui_sources_balanced() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        let id = app.ui.project.add_track(TrackKind::Midi);
        app.ui.selected_track = Some(id);
        app.takes.insert(id, take(id, 0.0));
        app.perform(UiAction::NoteOn {
            track: id,
            note: 60,
            velocity: 0.2,
        });
        app.route_midi_events(vec![
            event(MidiMessage::NoteOn {
                channel: 0,
                pitch: 60,
                velocity: 0.4,
            }),
            event(MidiMessage::ControlChange {
                channel: 0,
                controller: 123,
                value: 0,
            }),
        ]);
        assert_eq!(app.live_notes.pitches(), vec![(id, 60)]);
        assert_eq!(
            app.takes.values().next().unwrap().preview(1.0).held_notes,
            vec![60]
        );
        app.perform(UiAction::NoteOff {
            track: id,
            note: 60,
        });
        assert!(app.live_notes.pitches().is_empty());
        app.perform(UiAction::NoteOn {
            track: id,
            note: 64,
            velocity: 0.3,
        });
        app.perform(UiAction::Panic);
        assert!(app.live_notes.pitches().is_empty());
        assert!(app.takes.values().next().unwrap().active.is_empty());
        app.perform(UiAction::NoteOn {
            track: id,
            note: 67,
            velocity: 0.3,
        });
        app.perform(UiAction::Stop);
        assert!(app.live_notes.pitches().is_empty());
        assert!(app.takes.is_empty());
    }
    #[test]
    fn midi_take_keeps_hardware_velocity_bend_and_modulation() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        let id = app.ui.project.add_track(TrackKind::Midi);
        app.ui.project.find_track_mut(id).unwrap().armed = true;
        app.ui.selected_track = Some(id);
        app.takes.insert(id, take(id, 0.0));
        let incoming = [[0x90, 69, 22], [0xe0, 5, 99], [0xb0, 1, 74], [0xe0, 0, 64], [0x80, 69, 0]];
        app.route_midi_events(incoming.into_iter().map(|data| event(midi_io::decode_message(&data).unwrap())).collect());
        app.stop_recording();
        let clip = &app.ui.project.find_track(id).unwrap().clips[0];
        let notes = clip.effective_notes();
        assert_eq!(notes.len(), 1);
        assert_eq!((notes[0].pitch, notes[0].velocity), (69, 22.0 / 127.0));
        let controls: Vec<_> = clip.midi_controls.iter().map(|point| point.control).collect();
        assert_eq!(controls, [
            MidiControl::PitchBend(12677), MidiControl::Modulation(74), MidiControl::PitchBend(8192),
        ]);
        let path = directory.path().join("Expression take.json");
        app.ui.project.save(&path).unwrap();
        let restored = Project::load(path).unwrap();
        assert_eq!(restored.find_track(id).unwrap().clips[0].midi_controls, clip.midi_controls);
    }

    #[test]
    fn instrument_parameter_edits_are_saved_and_undo_as_one_gesture() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        let id = app.ui.project.add_track(TrackKind::Midi);
        app.ui.project.find_track_mut(id).unwrap().plugin = Some(instrument(
            "CFB7E9244E194DBCAC304C40AA04765A", "Noctave Piano",
        ));
        app.parameter_track = Some(id);
        app.parameters.push(UiParameter {
            id: 9, name: "Room Mix".into(), value: 0.2, default_value: 0.2, step_count: 0,
            read_only: false, can_automate: true, pending: false, display: "17%".into(), unit: "%".into(),
        });
        app.perform(UiAction::SetParameter { track: id, id: 9, value: 0.5 });
        app.perform(UiAction::SetParameter { track: id, id: 9, value: 0.6 });
        let path = directory.path().join("Instrument edits.json");
        app.ui.project.save(&path).unwrap();
        let restored = Project::load(path).unwrap();
        assert_eq!(restored.find_track(id).unwrap().plugin.as_ref().unwrap().parameters[&9], 0.6);
        assert!(app.ui.undo());
        assert!(app.ui.project.find_track(id).unwrap().plugin.as_ref().unwrap().parameters.is_empty());
    }

    #[test]
    fn piano_take_saves_pedal_motion_without_lengthening_the_key_press() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        let id = app.ui.project.add_track(TrackKind::Midi);
        let track = app.ui.project.find_track_mut(id).unwrap();
        track.armed = true;
        track.plugin = Some(instrument("CFB7E9244E194DBCAC304C40AA04765A", "Noctave Piano"));
        app.ui.selected_track = Some(id);
        app.takes.insert(id, take(id, 0.0));
        let burst = [[0x90, 60, 65], [0xb0, 64, 127], [0x80, 60, 0]];
        app.route_midi_events(burst.into_iter().map(|data| event(midi_io::decode_message(&data).unwrap())).collect());
        assert!(app.sustained.contains(&(id, 0)));
        assert!(app.takes[&id].active.is_empty());
        assert_eq!(app.takes[&id].notes.len(), 1);
        app.route_midi_events(vec![event(midi_io::decode_message(&[0xb0, 64, 0]).unwrap())]);
        app.stop_recording();
        let clip = &app.ui.project.find_track(id).unwrap().clips[0];
        assert_eq!(clip.effective_notes().len(), 1);
        assert_eq!(clip.midi_controls.iter().map(|point| point.control).collect::<Vec<_>>(), [MidiControl::Sustain(127), MidiControl::Sustain(0)]);
    }

    #[test]
    fn unloading_one_instrument_clears_only_its_live_key_highlights() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        let first = app.ui.project.add_track(TrackKind::Midi);
        let second = app.ui.project.add_track(TrackKind::Midi);
        app.note(first, 60, 0.3, true);
        app.note(second, 64, 0.3, true);
        app.perform(UiAction::UnloadPlugin { track: first });
        assert_eq!(app.live_notes.pitches(), vec![(second, 64)]);
        app.connect_midi(None, false);
        assert!(app.live_notes.pitches().is_empty());
    }
    #[test]
    fn close_finalizes_take_and_saves_only_after_explicit_save_choice() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("session.json");
        let mut app = offline_app(directory.path());
        let id = app.ui.project.add_track(TrackKind::Midi);
        app.ui.project.save(&path).unwrap();
        app.ui.project_path = Some(path.clone());
        app.ui.selected_track = Some(id);
        let mut recorded = take(id, 0.0);
        recorded.capture(60, 0.8, true, 0.0);
        app.takes.insert(id, recorded);
        let token = Arc::new(AtomicBool::new(false));
        app.render_cancellations.push(token.clone());
        app.request_close();
        app.advance_close();
        assert!(app.close_prompt && !app.closing);
        assert!(app.close_request.is_none());
        assert!(!token.load(Ordering::Relaxed));
        assert!(Project::load(&path).unwrap().tracks[0].clips.is_empty());
        assert_eq!(
            app.ui.project.tracks[0].clips[0].effective_notes()[0].pitch,
            60
        );
        app.choose_close(close_flow::CloseChoice::Save);
        app.advance_close();
        assert!(app.closing && !app.close_prompt && !app.ui.dirty);
        assert!(token.load(Ordering::Relaxed));
        assert_eq!(
            Project::load(path).unwrap().tracks[0].clips[0].effective_notes()[0].pitch,
            60
        );
    }
    #[test]
    fn close_waits_for_barrier_but_cannot_wait_forever() {
        let (_tx, rx) = crossbeam_channel::bounded(1);
        let mut request = CloseRequest {
            started: Instant::now(),
            barrier: Some(rx),
        };
        assert!(!request.complete());
        request.started = Instant::now() - Duration::from_secs(3);
        assert!(request.complete());
    }
    #[test]
    fn close_save_failure_keeps_edits_and_cancel_or_discard_remain_available() {
        let directory = tempfile::tempdir().unwrap();
        let blocked = directory.path().join("not-a-directory");
        std::fs::write(&blocked, b"keep this file").unwrap();
        let mut app = offline_app(directory.path());
        app.ui.project_path = Some(blocked.join("session.json"));
        let id = app.ui.project.add_track(TrackKind::Midi);
        app.ui
            .project
            .find_track_mut(id)
            .unwrap()
            .clips
            .push(Clip::midi("Unwritten edits", 0.0, 4.0, Vec::new()));
        app.ui.project_changed();
        app.request_close();
        assert!(app.close_prompt && app.close_recovery_error.is_none());
        app.choose_close(close_flow::CloseChoice::Save);
        assert!(!app.closing && app.close_request.is_none());
        assert!(app.close_prompt && app.close_recovery_error.is_some());
        assert_eq!(app.ui.project.find_track(id).unwrap().clips.len(), 1);
        assert_eq!(std::fs::read(&blocked).unwrap(), b"keep this file");
        app.choose_close(close_flow::CloseChoice::Cancel);
        assert!(!app.close_prompt && !app.close_check_pending && app.ui.dirty);
        app.request_close();
        app.choose_close(close_flow::CloseChoice::Discard);
        app.advance_close();
        assert!(app.closing);
        assert_eq!(std::fs::read(blocked).unwrap(), b"keep this file");
    }

    #[test]
    fn unchanged_close_skips_unsaved_prompt() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        app.request_close();
        assert!(!app.close_prompt && !app.close_check_pending);
        assert!(app.closing);
    }

    #[test]
    fn close_check_timeout_offers_discard_even_if_the_audio_worker_never_replies() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        app.close_check_pending = true;
        app.close_check_started = Some(Instant::now() - Duration::from_secs(4));
        app.snapshot = Some(SnapshotAction::CloseCheck);
        app.advance_close();
        assert!(app.close_prompt && app.close_recovery_error.is_some());
        assert!(!app.close_check_pending && !app.closing);
        app.choose_close(close_flow::CloseChoice::Discard);
        app.advance_close();
        assert!(app.closing);
    }

    #[test]
    fn cancel_count_in_restores_loop_and_valid_frozen_cache_without_creating_a_take() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        let track = app.ui.project.add_track(TrackKind::Midi);
        let cache = TrackRenderCache {
            path: "cache.wav".into(),
            signature: model::render_signature(
                app.ui.project.find_track(track).unwrap(),
                120.0,
                [4, 4],
            ),
            length_beats: 4.0,
            storage: crate::cache::CacheStorage::Persistent,
        };
        app.pending_recording = Some(recording_count_in::PendingRecording {
            request: Uuid::new_v4(),
            track,
            midi_tracks: vec![track],
            original_caches: HashMap::from([(track, cache.clone())]),
        });
        app.saved_loop = Some([4.0, 8.0]);
        app.stop_recording();
        assert!(app.pending_recording.is_none() && app.takes.is_empty());
        assert_eq!(app.ui.project.loop_region, Some([4.0, 8.0]));
        assert_eq!(
            app.ui.project.tracks[0]
                .render_cache
                .as_ref()
                .unwrap()
                .signature,
            cache.signature
        );
        assert!(!app.ui.dirty);
    }

    #[test]
    fn midi_count_in_rejects_ui_and_controller_notes_before_the_audible_start() {
        let now = Instant::now();
        let mut recorded = take(Uuid::new_v4(), 8.0);
        recorded.started_at = now + Duration::from_millis(30);
        assert!(recorded.beat_at(8.0, &Project::new(), None, now).is_none());
        assert!(
            recorded
                .beat_at(8.0, &Project::new(), Some(now), now)
                .is_none()
        );
        assert_eq!(
            recorded.beat_at(
                8.0,
                &Project::new(),
                Some(recorded.started_at),
                recorded.started_at
            ),
            Some(8.0)
        );
    }

    #[test]
    fn cancelling_unsaved_close_keeps_project_and_resumes_live_input() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        let track = app.ui.project.add_track(TrackKind::Midi);
        app.ui.selected_track = Some(track);
        app.ui.project_changed();
        let before = serde_json::to_string(&app.ui.project).unwrap();
        app.request_close();
        app.choose_close(close_flow::CloseChoice::Cancel);
        assert_eq!(serde_json::to_string(&app.ui.project).unwrap(), before);
        assert!(app.ui.dirty && !app.closing && app.close_request.is_none());
        app.route_midi_events(vec![event(MidiMessage::NoteOn {
            channel: 0,
            pitch: 60,
            velocity: 0.5,
        })]);
        assert_eq!(app.live_notes.pitches(), vec![(track, 60)]);
    }
    #[test]
    fn replacement_requires_writable_recovery_for_the_active_document() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = offline_app(dir.path());
        let named = dir.path().join("my-take.json");
        app.ui.project_path = Some(named.clone());
        assert!(app.keep_recovery_before_replace());
        assert_eq!(Project::load_recovery(&named).unwrap().id, app.ui.project.id);
        let invalid = dir.path().join("regular-file");
        std::fs::write(&invalid, b"x").unwrap();
        app.ui.project_path = Some(invalid.join("blocked.json"));
        assert!(!app.keep_recovery_before_replace());
        assert!(app.message.contains("Recovery write failed"));
    }

    #[test]
    fn opening_a_session_offers_the_newer_autosave_without_discarding_the_active_session() {
        let directory = tempfile::tempdir().unwrap();
        let saved = directory.path().join("session.json");
        let mut project = Project::new();
        project.name = "Last manual save".into();
        project.save(&saved).unwrap();
        project.name = "Newer autosave".into();
        project.save_recovery(&saved).unwrap();
        std::fs::OpenOptions::new().write(true).open(&saved).unwrap()
            .set_modified(std::time::SystemTime::now() - Duration::from_secs(30)).unwrap();

        let mut app = offline_app(directory.path());
        let active_project = app.ui.project.id;
        app.playback_start = 8.0;
        app.ui.dirty = true;
        app.load_project_with_recovery_choice(&saved, || RecoveryChoice::Cancel);
        assert_eq!(app.ui.project.id, active_project);
        assert_eq!(app.playback_start, 8.0);
        assert!(app.ui.dirty);

        app.load_project_with_recovery_choice(&saved, || RecoveryChoice::OpenSaved);
        assert_eq!(app.ui.project.name, "Last manual save");
        assert!(!app.ui.dirty);

        app.load_project_with_recovery_choice(&saved, || RecoveryChoice::Recover);
        assert_eq!(app.ui.project.name, "Newer autosave");
        assert_eq!(app.ui.project_path.as_deref(), Some(saved.as_path()));
        assert!(app.ui.dirty);
        assert_eq!(Project::load(&saved).unwrap().name, "Last manual save");
    }

    #[test]
    fn relative_project_load_anchors_recovery_and_does_not_modify_saved_session() {
        let root = std::env::current_dir().unwrap();
        let directory = tempfile::tempdir_in(&root).unwrap();
        let saved = directory.path().join("session.json");
        Project::new().save(&saved).unwrap();
        let original = std::fs::read(&saved).unwrap();
        let relative = saved.strip_prefix(&root).unwrap();
        let mut app = offline_app(directory.path());
        app.load_project(relative);
        assert_eq!(app.ui.project_path, Some(saved.clone()));
        assert!(app.directory.is_absolute());
        app.ui.project.name = "Unsaved changes".into();
        app.ui.project_changed();
        app.request_close();
        assert!(app.close_prompt && !app.closing);
        app.choose_close(close_flow::CloseChoice::Discard);
        app.advance_close();
        assert!(app.closing);
        assert_eq!(std::fs::read(&saved).unwrap(), original);
        assert!(!Project::recovery_path(&saved).exists());
    }
    #[test]
    fn runtime_settings_scan_cache_and_new_sessions_use_startup_root() {
        let directory = tempfile::tempdir().unwrap();
        let startup_root = directory.path().join("portable-daw");
        std::fs::create_dir_all(&startup_root).unwrap();
        let mut app = offline_app(directory.path());
        app.runtime_root = startup_root.clone();
        // Exercise real writes without changing process-global CWD, which
        // would race other tests and model the vendor's bug in our own suite.
        app.connect_midi(None, true);
        let preferences: MidiPreferences = serde_json::from_slice(
            &std::fs::read(startup_root.join("midi-settings.json")).unwrap(),
        )
        .unwrap();
        assert!(!preferences.auto_connect);
        assert_eq!(
            app.config_path("audio-settings.json"),
            startup_root.join("audio-settings.json")
        );
        let (tx, rx) = mpsc::channel();
        app.jobs.push(rx);
        tx.send(JobResult::Scan(plugins::PluginScanReport::default()))
            .unwrap();
        app.events();
        assert!(startup_root.join("plugins-cache.json").is_file());
        assert!(startup_root.join("plugin-scan.json").is_file());
        assert!(!directory.path().join("plugins-cache.json").exists());
        app.perform(UiAction::New);
        assert!(app.directory.starts_with(startup_root.join("sessions")));
        assert!(app.directory.join("assets/audio").is_dir());
    }
    #[test]
    fn disconnected_worker_barrier_does_not_block_close() {
        let (tx, rx) = crossbeam_channel::bounded(1);
        drop(tx);
        let request = CloseRequest {
            started: Instant::now(),
            barrier: Some(rx),
        };
        assert!(request.complete());
    }
    #[test]
    fn midi_auto_connection_respects_explicit_disconnect_and_remembered_device() {
        let ports = vec![midi_io::MidiPort {
            index: 0,
            name: "Keys".into(),
        }];
        assert_eq!(
            preferred_midi_port(&ports, &MidiPreferences::default()),
            Some(0)
        );
        assert_eq!(
            preferred_midi_port(
                &ports,
                &MidiPreferences {
                    input_name: None,
                    auto_connect: false
                }
            ),
            None
        );
        assert_eq!(
            preferred_midi_port(
                &ports,
                &MidiPreferences {
                    input_name: Some("Missing".into()),
                    auto_connect: true
                }
            ),
            None
        );
        let mut multiple = ports;
        multiple.push(midi_io::MidiPort {
            index: 1,
            name: "Pads".into(),
        });
        assert_eq!(
            preferred_midi_port(&multiple, &MidiPreferences::default()),
            None
        );
        assert_eq!(
            preferred_midi_port(
                &multiple,
                &MidiPreferences {
                    input_name: Some("Pads".into()),
                    auto_connect: true
                }
            ),
            Some(1)
        );
    }

    #[test]
    fn cancelled_analysis_cannot_finish_or_replace_a_newer_request() {
        let mut jobs = AnalysisJobs::default();
        let (old, old_token) = jobs.start();
        assert!(jobs.cancel());
        assert!(old_token.load(Ordering::Relaxed));
        assert!(!jobs.pending());

        let (new, new_token) = jobs.start();
        // This is the gate used by JobResult::Analysis before clearing pending
        // state or writing analysis notes/message, even if the old job completed
        // just before its user pressed Cancel.
        assert!(!jobs.finish(old));
        assert!(jobs.pending());
        assert!(!new_token.load(Ordering::Relaxed));
        assert!(jobs.finish(new));
        assert!(!jobs.pending());
        assert!(!jobs.finish(new));
    }

    fn add_idea_source(app: &mut App, track: Uuid, name: &str, start: f64) -> Uuid {
        let source = Uuid::new_v4();
        app.ui
            .project
            .find_track_mut(track)
            .unwrap()
            .clips
            .push(Clip {
                id: source,
                name: name.into(),
                start_beat: start,
                length_beats: 4.0,
                source_offset_beats: 0.0,
                source_clip: None,
                audio_edit: Default::default(),
                warp_source: None,
                midi_controls: Vec::new(),
                locked: false,
                content: ClipContent::Audio {
                    path: app
                        .directory
                        .join(format!("{source}.wav"))
                        .to_string_lossy()
                        .into_owned(),
                    peaks: vec![0.5],
                    source_duration_seconds: 2.0,
                },
            });
        source
    }
    fn detected_idea(pitch: u8) -> analysis::AnalysisResult {
        analysis::AnalysisResult {
            notes: vec![Note {
                pitch,
                start_beat: 0.17,
                length_beats: 0.43,
                velocity: 0.7,
                string_position: None,
            }],
            observations: vec![ideas::PitchObservation {
                frequency_hz: 440.0 * 2.0_f32.powf((pitch as f32 - 69.0) / 12.0),
                confidence: 0.97,
            }],
            phrases: vec![ideas::PhraseRange {
                start_beat: 0.17,
                end_beat: 0.6,
            }],
            confidence: 0.97,
            warnings: vec!["Detected acoustic evidence".into()],
        }
    }
    fn commit_detected_idea(app: &mut App, track: Uuid, source: Uuid, pitch: u8) {
        let role = app
            .ui
            .project
            .find_track(track)
            .unwrap()
            .role
            .as_deref()
            .unwrap_or("melody");
        let signature = ideas::source_signature(
            &app.ui.project,
            app.ui.project.find_clip(source).unwrap(),
            role,
        );
        assert!(app.store_idea_analysis(
            app.ui.project.id,
            track,
            source,
            signature,
            detected_idea(pitch)
        ));
    }
    fn deliver_analysis_job(
        app: &mut App,
        request: Uuid,
        track: Uuid,
        source: Uuid,
        signature: String,
        pitch: u8,
    ) {
        let (tx, rx) = mpsc::channel();
        tx.send(JobResult::Analysis {
            request,
            project: app.ui.project.id,
            track,
            source,
            signature,
            result: Ok(detected_idea(pitch)),
        })
        .unwrap();
        app.jobs.push(rx);
        app.events();
    }

    #[test]
    fn idea_instrument_drop_reuses_one_sampler_and_first_apply_promotes_its_preview() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        let idea = app.ui.project.add_track(TrackKind::Idea);
        app.ui.project.find_track_mut(idea).unwrap().role = Some("Melody".into());
        let source = add_idea_source(&mut app, idea, "Original humming", 8.0);
        commit_detected_idea(&mut app, idea, source, 60);
        app.ui.select_clip(source);
        let original_source =
            serde_json::to_value(app.ui.project.find_clip(source).unwrap()).unwrap();
        let original_evidence =
            serde_json::to_value(app.ui.project.raw_idea(source).unwrap()).unwrap();
        let before_drop = serde_json::to_vec(&app.ui.project).unwrap();
        let bbc = instrument("BBC-Piano", "BBC Symphony Orchestra");
        app.perform(UiAction::AddIdeaPreviewInstrument {
            idea,
            plugin: bbc.clone(),
        });
        let preview = app.ui.idea_audition_track().unwrap();
        assert_eq!(app.ui.project.tracks.len(), 2);
        assert!(app.ui.is_ideas_workspace());
        assert_eq!(app.ui.selected_track, Some(idea));
        assert_eq!(app.ui.selected_clip_id(), Some(source));
        assert!(!app.ui.project.find_track(preview).unwrap().armed);
        assert!(!app.ui.project.find_track(preview).unwrap().monitor);
        assert!(!app.ui.instrument_parameters_visible());
        undo_project_for_test(&mut app);
        assert_eq!(serde_json::to_vec(&app.ui.project).unwrap(), before_drop);

        app.perform(UiAction::AddIdeaPreviewInstrument {
            idea,
            plugin: bbc.clone(),
        });
        let preview = app.ui.idea_audition_track().unwrap();
        // A repeated browser drop must preserve a chosen Piano patch and values.
        let saved = app
            .ui
            .project
            .find_track_mut(preview)
            .unwrap()
            .plugin
            .as_mut()
            .unwrap();
        saved.state = vec![1, 7, 21];
        saved.parameters.insert(10, 0.75);
        let before_repeat = serde_json::to_vec(&app.ui.project).unwrap();
        // Reopening before Apply must still use this dedicated empty preview.
        app.ui.project = serde_json::from_slice(&before_repeat).unwrap();
        assert_eq!(app.ui.idea_preview_instrument_target(idea), Some(preview));
        app.perform(UiAction::AddIdeaPreviewInstrument { idea, plugin: bbc });
        assert_eq!(app.ui.idea_audition_track(), Some(preview));
        assert_eq!(serde_json::to_vec(&app.ui.project).unwrap(), before_repeat);

        app.perform(UiAction::ApplyIdeaInterpretation { track: idea });
        assert_eq!(app.ui.project.tracks.len(), 2);
        let applied = app.ui.project.find_track(preview).unwrap();
        assert_eq!(applied.clips[0].source_clip, Some(source));
        assert_eq!(applied.clips[0].start_beat, 8.0);
        assert_eq!(applied.plugin.as_ref().unwrap().state, vec![1, 7, 21]);
        assert_eq!(
            applied.plugin.as_ref().unwrap().parameters.get(&10),
            Some(&0.75)
        );
        assert!(!app.ui.is_ideas_workspace());
        assert_eq!(
            serde_json::to_value(app.ui.project.find_clip(source).unwrap()).unwrap(),
            original_source
        );
        assert_eq!(
            serde_json::to_value(app.ui.project.raw_idea(source).unwrap()).unwrap(),
            original_evidence
        );
        undo_project_for_test(&mut app);
        assert_eq!(serde_json::to_vec(&app.ui.project).unwrap(), before_repeat);

        app.ui.select_clip(source);
        app.perform(UiAction::ApplyIdeaInterpretation { track: idea });
        let old_midi = serde_json::to_value(app.ui.project.find_track(preview).unwrap()).unwrap();
        app.ui.select_clip(source);
        app.perform(UiAction::ApplyIdeaInterpretation { track: idea });
        assert_eq!(app.ui.project.tracks.len(), 3);
        assert_eq!(
            serde_json::to_value(app.ui.project.find_track(preview).unwrap()).unwrap(),
            old_midi
        );
    }

    #[test]
    fn idea_instrument_changes_replace_only_owned_empty_preview_tracks() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        let idea = app.ui.project.add_track(TrackKind::Idea);
        let source = add_idea_source(&mut app, idea, "Keep raw", 0.0);
        app.ui.select_clip(source);
        app.perform(UiAction::AddIdeaPreviewInstrument {
            idea,
            plugin: instrument("Piano", "Piano"),
        });
        let preview = app.ui.idea_audition_track().unwrap();
        app.perform(UiAction::AddIdeaPreviewInstrument {
            idea,
            plugin: instrument("Strings", "Strings"),
        });
        assert_eq!(app.ui.idea_audition_track(), Some(preview));
        assert_eq!(app.ui.project.tracks.len(), 2);
        app.ui
            .project
            .find_track_mut(preview)
            .unwrap()
            .clips
            .push(Clip::midi("Edited independently", 0.0, 4.0, vec![]));
        app.ui.project_changed();
        let edited = serde_json::to_value(app.ui.project.find_track(preview).unwrap()).unwrap();
        let before = serde_json::to_vec(&app.ui.project).unwrap();
        app.perform(UiAction::AddIdeaPreviewInstrument {
            idea,
            plugin: instrument("Flute", "Flute"),
        });
        assert_ne!(app.ui.idea_audition_track(), Some(preview));
        assert_eq!(app.ui.project.tracks.len(), 3);
        assert_eq!(
            serde_json::to_value(app.ui.project.find_track(preview).unwrap()).unwrap(),
            edited
        );
        assert_eq!(app.ui.selected_clip_id(), Some(source));
        assert!(app.ui.is_ideas_workspace());
        undo_project_for_test(&mut app);
        assert_eq!(serde_json::to_vec(&app.ui.project).unwrap(), before);
    }

    #[test]
    fn idea_drop_keeps_applied_same_class_bbc_patch_separate_from_its_preview() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        let midi = app.ui.project.add_track(TrackKind::Midi);
        let mut piano = instrument("BBC-Piano", "BBC Symphony Orchestra");
        // BBC strings and piano share one VST3 class. A browser drop cannot
        // infer the current patch or adopt the existing strings arrangement.
        piano.state = vec![2, 4, 6];
        app.ui.project.find_track_mut(midi).unwrap().plugin = Some(piano.clone());
        app.ui
            .project
            .find_track_mut(midi)
            .unwrap()
            .clips
            .push(Clip::midi("Existing arrangement", 0.0, 4.0, vec![]));
        let idea = app.ui.project.add_track(TrackKind::Idea);
        let source = add_idea_source(&mut app, idea, "Original", 0.0);
        app.ui.select_clip(source);
        let original = serde_json::to_value(app.ui.project.find_track(midi).unwrap()).unwrap();
        let before = serde_json::to_vec(&app.ui.project).unwrap();
        piano.state.clear();
        app.perform(UiAction::AddIdeaPreviewInstrument {
            idea,
            plugin: piano,
        });
        let preview = app.ui.idea_audition_track().unwrap();
        assert_ne!(preview, midi);
        assert_eq!(app.ui.idea_preview_instrument_target(idea), Some(preview));
        assert_eq!(app.ui.project.tracks.len(), 3);
        assert_eq!(
            serde_json::to_value(app.ui.project.find_track(midi).unwrap()).unwrap(),
            original
        );
        assert!(
            app.ui
                .project
                .find_track(preview)
                .unwrap()
                .plugin
                .as_ref()
                .unwrap()
                .state
                .is_empty()
        );
        assert_eq!(app.ui.selected_clip_id(), Some(source));
        assert!(app.ui.is_ideas_workspace());
        app.ui
            .project
            .find_track_mut(preview)
            .unwrap()
            .plugin
            .as_mut()
            .unwrap()
            .state = vec![1, 1, 1];
        assert_eq!(
            serde_json::to_value(app.ui.project.find_track(midi).unwrap()).unwrap(),
            original
        );
        undo_project_for_test(&mut app);
        assert_eq!(serde_json::to_vec(&app.ui.project).unwrap(), before);
    }

    #[test]
    fn interpreted_idea_apply_keeps_native_synth_and_excludes_percussion_audition() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        app.perform(UiAction::LoadNativeSynth {
            track: None,
            settings: noctave_lab::synth::SynthPreset::WarmKeys.settings(),
        });
        let synth_id = app.ui.project.tracks[0].id;
        app.perform(UiAction::LoadNativeDrums {
            track: None,
            settings: Default::default(),
        });
        let track = app.ui.project.add_track(TrackKind::Idea);
        app.ui.project.find_track_mut(track).unwrap().role = Some("Melody".into());
        let source = add_idea_source(&mut app, track, "Melody source", 0.0);
        commit_detected_idea(&mut app, track, source, 60);
        app.ui.select_clip(source);
        let ctx = egui::Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            let _ = app.ui.show(ctx, &AudioView::default());
        });
        assert_eq!(app.ui.idea_audition_track(), Some(synth_id));
        let before = serde_json::to_vec(&app.ui.project).unwrap();
        app.perform(UiAction::ApplyIdeaInterpretation { track });
        let interpreted = app.ui.project.tracks.last().unwrap();
        assert_eq!(
            interpreted.native_instrument,
            app.ui
                .project
                .find_track(synth_id)
                .unwrap()
                .native_instrument
        );
        assert!(interpreted.plugin.is_none());
        assert_eq!(interpreted.clips[0].source_clip, Some(source));
        undo_project_for_test(&mut app);
        assert_eq!(serde_json::to_vec(&app.ui.project).unwrap(), before);
    }

    #[test]
    fn raw_idea_selected_source_applies_persisted_notes_and_one_undo_preserves_old_edits() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        let track = app.ui.project.add_track(TrackKind::Idea);
        app.ui.project.find_track_mut(track).unwrap().role = Some("Bass".into());
        let first = add_idea_source(&mut app, track, "First take", 8.0);
        let last = add_idea_source(&mut app, track, "Last take", 16.0);
        commit_detected_idea(&mut app, track, first, 69);
        commit_detected_idea(&mut app, track, last, 72);
        let old_midi = app.ui.project.add_track(TrackKind::Midi);
        let instrument_track = app.ui.project.find_track_mut(old_midi).unwrap();
        instrument_track.plugin = Some(instrument(strings::NOCTAVE_BASS_CLASS, "Noctave Bass"));
        refresh_noctave_layout(instrument_track);
        let mut old_clip = Clip::midi(
            "Manually edited",
            8.0,
            4.0,
            vec![Note {
                pitch: 50,
                start_beat: 0.25,
                length_beats: 1.25,
                velocity: 0.42,
                string_position: None,
            }],
        );
        old_clip.source_clip = Some(first);
        old_clip.locked = true;
        instrument_track.clips.push(old_clip);
        let old_json = serde_json::to_string(&app.ui.project).unwrap();
        app.ui.select_clip(first);
        let ctx = egui::Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            let _ = app.ui.show(ctx, &AudioView::default());
        });
        assert_eq!(app.ui.idea_audition_track(), Some(old_midi));
        app.perform(UiAction::ApplyIdeaInterpretation { track });
        let added = app.ui.project.tracks.last().unwrap();
        assert_eq!(added.clips[0].source_clip, Some(first));
        assert_eq!(added.clips[0].start_beat, 8.0);
        assert_eq!(added.clips[0].effective_notes()[0].pitch, 45);
        assert_eq!(added.role.as_deref(), Some("Bass"));
        assert_eq!(
            added.plugin.as_ref().unwrap().class_id,
            strings::NOCTAVE_BASS_CLASS
        );
        assert_eq!(
            added.string_layout,
            app.ui.project.find_track(old_midi).unwrap().string_layout
        );
        let midi_file = directory.path().join("ideas.mid");
        app.ui.project.export_midi(&midi_file).unwrap();
        assert!(!midi_io::import_file(&midi_file).unwrap().tracks.is_empty());
        undo_project_for_test(&mut app);
        assert_eq!(serde_json::to_string(&app.ui.project).unwrap(), old_json);
    }

    #[test]
    fn raw_idea_stale_cancelled_and_whole_locked_jobs_never_replace_saved_evidence() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        let track = app.ui.project.add_track(TrackKind::Idea);
        let source = add_idea_source(&mut app, track, "Original", 8.0);
        commit_detected_idea(&mut app, track, source, 69);
        let signature = app
            .ui
            .project
            .raw_idea(source)
            .unwrap()
            .analysis
            .as_ref()
            .unwrap()
            .signature
            .clone();
        let (cancelled, _) = app.analysis_jobs.start();
        app.analysis_jobs.cancel();
        let before = serde_json::to_string(&app.ui.project).unwrap();
        deliver_analysis_job(&mut app, cancelled, track, source, signature.clone(), 72);
        assert_eq!(serde_json::to_string(&app.ui.project).unwrap(), before);
        let (stale, _) = app.analysis_jobs.start();
        app.ui
            .project
            .find_clip_mut(source)
            .unwrap()
            .source_offset_beats = 0.25;
        let before = serde_json::to_string(&app.ui.project).unwrap();
        deliver_analysis_job(&mut app, stale, track, source, signature.clone(), 72);
        assert_eq!(serde_json::to_string(&app.ui.project).unwrap(), before);
        app.ui
            .project
            .find_clip_mut(source)
            .unwrap()
            .source_offset_beats = 0.0;
        let (locked, _) = app.analysis_jobs.start();
        app.ui.project.raw_idea_mut(source).unwrap().settings.locked = true;
        let before = serde_json::to_string(&app.ui.project).unwrap();
        deliver_analysis_job(&mut app, locked, track, source, signature, 72);
        assert_eq!(serde_json::to_string(&app.ui.project).unwrap(), before);
        assert!(!app.analysis_jobs.pending());
    }

    #[test]
    fn detector_v4_reanalysis_keeps_locked_interpretation_and_existing_midi() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        let track = app.ui.project.add_track(TrackKind::Idea);
        app.ui.project.find_track_mut(track).unwrap().role = Some("Humming / vocal melody".into());
        let source = add_idea_source(&mut app, track, "Held humming", 0.0);
        commit_detected_idea(&mut app, track, source, 69);
        let idea = app.ui.project.raw_idea_mut(source).unwrap();
        let old = idea.analysis.as_mut().unwrap();
        let mut extra = old.raw_notes[0].clone();
        extra.start_beat = 1.0;
        old.raw_notes.push(extra.clone());
        old.notes.push(extra);
        old.observations.push(old.observations[0].clone());
        old.phrases[0].end_beat = 1.43;
        old.detector_version = 3;
        old.signature = old.signature.replacen("idea-v4-", "idea-v3-", 1);
        idea.settings.lock_pitch = true;
        idea.settings.lock_rhythm = true;
        let locked = old.notes.clone();
        let existing = app.ui.project.add_track(TrackKind::Midi);
        app.ui
            .project
            .find_track_mut(existing)
            .unwrap()
            .clips
            .push(Clip::midi("Prior edit", 0.0, 4.0, locked.clone()));
        let original_midi =
            serde_json::to_value(app.ui.project.find_track(existing).unwrap()).unwrap();
        let original_source =
            serde_json::to_value(app.ui.project.find_clip(source).unwrap()).unwrap();
        app.ui.project.validate().unwrap();
        assert!(valid_idea_analysis(&app.ui.project, source).is_none());

        let signature = ideas::source_signature(
            &app.ui.project,
            app.ui.project.find_clip(source).unwrap(),
            "Humming / vocal melody",
        );
        assert!(app.store_idea_analysis(
            app.ui.project.id,
            track,
            source,
            signature,
            detected_idea(72)
        ));
        let current = valid_idea_analysis(&app.ui.project, source).unwrap();
        assert_eq!(current.detector_version, 4);
        assert_eq!(current.raw_notes.len(), 1);
        assert_eq!(current.observations.len(), current.raw_notes.len());
        assert_eq!(current.notes, locked);
        assert_eq!(
            serde_json::to_value(app.ui.project.find_track(existing).unwrap()).unwrap(),
            original_midi
        );
        assert_eq!(
            serde_json::to_value(app.ui.project.find_clip(source).unwrap()).unwrap(),
            original_source
        );
        app.ui.project.validate().unwrap();
    }

    #[test]
    fn raw_idea_analysis_worker_uses_selected_trim_and_maps_evidence_to_tempo_ramp() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        let track = app.ui.project.add_track(TrackKind::Idea);
        let source = add_idea_source(&mut app, track, "Selected trimmed source", 8.0);
        add_idea_source(&mut app, track, "Later source without a WAV", 16.0);
        app.ui.project.tempo_map = vec![
            noctave_lab::tempo::TempoPoint::new(8.0, 120.0, noctave_lab::tempo::TempoCurve::Linear),
            noctave_lab::tempo::TempoPoint::new(9.0, 240.0, noctave_lab::tempo::TempoCurve::Step),
        ];
        let clip = app.ui.project.find_clip_mut(source).unwrap();
        clip.length_beats = 1.0 / 3.0;
        clip.source_offset_beats = 0.08;
        let path = match &mut clip.content {
            ClipContent::Audio {
                path,
                source_duration_seconds,
                ..
            } => {
                *source_duration_seconds = 0.5;
                PathBuf::from(&*path)
            }
            _ => unreachable!(),
        };
        let mut writer = hound::WavWriter::create(
            &path,
            hound::WavSpec {
                channels: 1,
                sample_rate: 8_000,
                bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float,
            },
        )
        .unwrap();
        for index in 0..4_000 {
            writer
                .write_sample((std::f32::consts::TAU * 440.0 * index as f32 / 8_000.0).sin() * 0.4)
                .unwrap();
        }
        writer.finalize().unwrap();
        let original = std::fs::read(&path).unwrap();
        app.ui.select_clip(source);
        app.analyze_idea(track);
        let deadline = Instant::now() + Duration::from_secs(3);
        while app.analysis_jobs.pending() && Instant::now() < deadline {
            app.events();
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(!app.analysis_jobs.pending());
        let result = valid_idea_analysis(&app.ui.project, source).expect(&app.message);
        assert!(!result.raw_notes.is_empty());
        assert!(result.raw_notes.iter().all(
            |note| note.pitch == 69 && note.start_beat + note.length_beats <= 1.0 / 3.0 + 1e-7
        ));
        assert!(
            result
                .phrases
                .iter()
                .all(|phrase| phrase.end_beat <= 1.0 / 3.0 + 1e-7)
        );
        assert_eq!(result.observations.len(), result.raw_notes.len());
        assert_eq!(result.source_length_beats, 1.0 / 3.0);
        assert_eq!(std::fs::read(&path).unwrap(), original);
        app.ui.project.validate().unwrap();
    }

    #[test]
    fn raw_idea_current_partial_locks_preserve_notes_and_cached_reinterpret_undo_is_one_gesture() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        let track = app.ui.project.add_track(TrackKind::Idea);
        let source = add_idea_source(&mut app, track, "Unchanged WAV", 8.0);
        commit_detected_idea(&mut app, track, source, 69);
        let signature = app
            .ui
            .project
            .raw_idea(source)
            .unwrap()
            .analysis
            .as_ref()
            .unwrap()
            .signature
            .clone();
        let (request, _) = app.analysis_jobs.start();
        app.ui
            .project
            .raw_idea_mut(source)
            .unwrap()
            .settings
            .lock_pitch = true;
        deliver_analysis_job(&mut app, request, track, source, signature, 72);
        let saved = app
            .ui
            .project
            .raw_idea(source)
            .unwrap()
            .analysis
            .as_ref()
            .unwrap();
        assert_eq!(saved.raw_notes[0].pitch, 72);
        assert_eq!(saved.notes[0].pitch, 69);
        let before = serde_json::to_string(&app.ui.project).unwrap();
        app.ui.checkpoint(); // The UI settings gesture owns this transaction.
        app.ui
            .project
            .raw_idea_mut(source)
            .unwrap()
            .settings
            .strength = ideas::InterpretationStrength::Loose;
        app.perform(UiAction::ReinterpretIdea { source });
        let changed = app
            .ui
            .project
            .raw_idea(source)
            .unwrap()
            .analysis
            .as_ref()
            .unwrap();
        assert_eq!(changed.notes[0].pitch, 69);
        assert_ne!(changed.notes[0].start_beat, 0.17);
        assert!(
            !app.directory.join(format!("{source}.wav")).exists(),
            "Cached reinterpret must not read the WAV"
        );
        undo_project_for_test(&mut app);
        assert_eq!(serde_json::to_string(&app.ui.project).unwrap(), before);
    }

    #[test]
    fn pretty_reinterpret_replaces_stale_messages_and_validates_before_storing() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        let track = app.ui.project.add_track(TrackKind::Idea);
        let source = add_idea_source(&mut app, track, "Preserved source", 8.0);
        commit_detected_idea(&mut app, track, source, 69);
        let original_clip = app.ui.project.find_clip(source).unwrap().clone();
        app.ui
            .project
            .raw_idea_mut(source)
            .unwrap()
            .analysis
            .as_mut()
            .unwrap()
            .warnings
            .push("Detector evidence retained".into());
        for index in 0..160 {
            let settings = &mut app.ui.project.raw_idea_mut(source).unwrap().settings;
            settings.strength = ideas::InterpretationStrength::Pretty;
            settings.pretty.scale = if index % 2 == 0 {
                ideas::PrettyScale::Auto
            } else {
                ideas::PrettyScale::Chromatic
            };
            settings.pretty.grid = if index % 2 == 0 {
                ideas::PrettyGrid::Sixteenth
            } else {
                ideas::PrettyGrid::Eighth
            };
            app.perform(UiAction::ReinterpretIdea { source });
            let warnings = &app
                .ui
                .project
                .raw_idea(source)
                .unwrap()
                .analysis
                .as_ref()
                .unwrap()
                .warnings;
            assert!(
                warnings
                    .iter()
                    .any(|warning| warning == "Detector evidence retained")
            );
            assert!(warnings.len() < 10);
            if index % 2 == 1 {
                assert!(
                    !warnings
                        .iter()
                        .any(|warning| warning.contains("Auto proposes")
                            || warning.contains("1/16 grid"))
                );
            }
            app.ui.project.validate().unwrap();
        }
        assert_eq!(
            serde_json::to_value(app.ui.project.find_clip(source).unwrap()).unwrap(),
            serde_json::to_value(original_clip).unwrap()
        );
        let idea = app.ui.project.raw_idea_mut(source).unwrap();
        idea.analysis.as_mut().unwrap().warnings =
            (0..128).map(|i| format!("Detector warning {i}")).collect();
        let previous = idea.analysis.clone();
        app.perform(UiAction::ReinterpretIdea { source });
        assert_eq!(app.ui.project.raw_idea(source).unwrap().analysis, previous);
        assert!(app.message.contains("document limit"));
        app.ui.project.validate().unwrap();
    }

    #[test]
    fn raw_idea_saved_evidence_is_available_after_load_and_preview_never_changes_editorial_state() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        let track = app.ui.project.add_track(TrackKind::Idea);
        let first = add_idea_source(&mut app, track, "First", 8.0);
        let last = add_idea_source(&mut app, track, "Second", 16.0);
        commit_detected_idea(&mut app, track, first, 69);
        commit_detected_idea(&mut app, track, last, 72);
        app.ui.project.find_track_mut(track).unwrap().armed = true;
        app.ui.project.find_track_mut(track).unwrap().monitor = true;
        app.ui.project.loop_region = Some([0.0, 4.0]);
        let path = directory.path().join("ideas.noctave.json");
        app.ui.project.save(&path).unwrap();
        app.load_project(&path);
        app.ui.select_clip(first);
        assert_eq!(app.selected_idea_analysis().unwrap().notes[0].pitch, 69);
        let original = serde_json::to_string(&app.ui.project).unwrap();
        let preview =
            idea_preview_project(&app.ui.project, first, IdeaPreviewMode::Raw, None).unwrap();
        assert!(preview.loop_region.is_none());
        assert_eq!(preview.find_track(track).unwrap().clips.len(), 1);
        assert_eq!(preview.raw_ideas.len(), 1);
        assert!(
            preview
                .tracks
                .iter()
                .all(|track| !track.armed && !track.monitor && !track.solo)
        );
        assert_eq!(serde_json::to_string(&app.ui.project).unwrap(), original);
        app.playback_start = 23.0;
        let request = Uuid::new_v4();
        app.idea_preview = Some(IdeaPreviewSession {
            request,
            source: first,
            mode: IdeaPreviewMode::Raw,
            position: 5.0,
            playing: false,
            harmony: false,
            bass: false,
            rhythm: false,
            mix: false,
            auto_mix: false,
            master: false,
        });
        assert!(!app.finish_idea_preview(Uuid::new_v4()));
        assert!(app.idea_preview.is_some());
        assert!(app.finish_idea_preview(request));
        assert!(app.idea_preview.is_none());
        assert_eq!(app.playback_start, 23.0);
        assert_eq!(serde_json::to_string(&app.ui.project).unwrap(), original);
    }

    #[test]
    #[ignore = "requires DAW_TEST_VST3 and an audio output device; run serially"]
    fn native_idea_phrase_preview_restores_checkpoint_and_project_for_raw_and_midi() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let local_settings = root.join("dist/audio-settings.json");
        let settings_path = std::env::var_os("DAW_TEST_AUDIO_SETTINGS")
            .map(PathBuf::from)
            .or_else(|| local_settings.exists().then_some(local_settings));
        let settings = settings_path.map_or_else(AudioSettings::default, |path| {
            serde_json::from_slice::<AudioSettings>(&std::fs::read(path).unwrap()).unwrap()
        });
        let plugin_path =
            std::env::var("DAW_TEST_VST3").expect("Set DAW_TEST_VST3 to an installed instrument");
        let descriptor = plugins::probe_descriptors(Path::new(&plugin_path))
            .unwrap()
            .into_iter()
            .find(plugins::PluginDescriptor::is_instrument)
            .expect("DAW_TEST_VST3 contains no instrument class");
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        let idea = app.ui.project.add_track(TrackKind::Idea);
        app.ui.project.find_track_mut(idea).unwrap().role = Some("Melody".into());
        let source = add_idea_source(&mut app, idea, "Two-second reference", 8.0);
        let wave_path = directory.path().join(format!("{source}.wav"));
        let mut writer = hound::WavWriter::create(
            &wave_path,
            hound::WavSpec {
                channels: 1,
                sample_rate: 8_000,
                bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float,
            },
        )
        .unwrap();
        for index in 0..16_000 {
            let sample = (std::f32::consts::TAU * 440.0 * index as f32 / 8_000.0).sin() * 0.2;
            writer.write_sample(sample).unwrap();
        }
        writer.finalize().unwrap();
        let result = analysis::analyze_reference_with_cancel(
            &model::load_wave(&wave_path).unwrap(),
            120.0,
            "Melody",
            &AtomicBool::new(false),
        )
        .unwrap();
        assert!(
            !result.notes.is_empty(),
            "The reference tone must produce pitched evidence"
        );
        let signature = ideas::source_signature(
            &app.ui.project,
            app.ui.project.find_clip(source).unwrap(),
            "Melody",
        );
        assert!(
            app.store_idea_analysis(app.ui.project.id, idea, source, signature, result),
            "{}",
            app.message
        );
        let target = app.ui.project.add_track(TrackKind::Midi);
        app.ui.project.find_track_mut(target).unwrap().plugin = Some(model::PluginRef {
            path: plugin_path,
            class_id: descriptor.class_id,
            name: descriptor.name,
            state: Vec::new(),
            parameters: Default::default(),
        });
        app.engine = Some(Engine::new(settings).unwrap());
        app.sync();
        app.engine.as_ref().unwrap().seek(4.0);
        app.engine.as_ref().unwrap().flush().unwrap();
        app.events();
        app.playback_start = 14.0;
        let original = serde_json::to_string(&app.ui.project).unwrap();
        for mode in [IdeaPreviewMode::Raw, IdeaPreviewMode::Interpreted] {
            app.perform(UiAction::PreviewIdea {
                source,
                mode,
                target: Some(target),
            });
            assert!(app.idea_preview.is_some(), "{}", app.message);
            let clip = app.ui.project.find_clip(source).unwrap();
            let duration = app
                .ui
                .project
                .tempo_timeline()
                .seconds_between(clip.start_beat, clip.end_beat());
            let deadline = Instant::now() + Duration::from_secs_f64(duration + 5.0);
            let mut audible = false;
            while app.idea_preview.is_some() && Instant::now() < deadline {
                audible |= app.engine.as_ref().unwrap().status().output_peak > 0.001;
                app.events();
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(
                app.idea_preview.is_none(),
                "Preview did not end: {}",
                app.message
            );
            app.engine.as_ref().unwrap().flush().unwrap();
            assert!(audible, "The isolated phrase was silent");
            assert!(!app.engine.as_ref().unwrap().status().playing);
            assert!((app.position() - 4.0).abs() < 0.01);
            assert_eq!(app.playback_start, 14.0);
            assert_eq!(serde_json::to_string(&app.ui.project).unwrap(), original);
        }
    }

    #[test]
    fn dropping_analysis_jobs_cooperatively_stops_the_worker() {
        let token = {
            let mut jobs = AnalysisJobs::default();
            jobs.start().1
        };
        assert!(token.load(Ordering::Relaxed));
    }

    #[test]
    fn playback_start_checkpoint_survives_stop_and_blocks_changes_during_recording() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        assert_eq!(app.playback_start, 0.0);
        app.perform(UiAction::SetPlaybackStart(28.0));
        app.perform(UiAction::Stop);
        app.perform(UiAction::Play);
        assert_eq!(app.playback_start, 28.0);
        let track = app.ui.project.add_track(TrackKind::Midi);
        app.takes.insert(track, take(track, 28.0));
        app.perform(UiAction::SetPlaybackStart(8.0));
        assert_eq!(app.playback_start, 28.0);
        app.stop_recording();
        app.perform(UiAction::SetPlaybackStart(0.0));
        assert_eq!(app.playback_start, 0.0);
        app.perform(UiAction::SetPlaybackStart(f64::NAN));
        assert_eq!(app.playback_start, 0.0);
    }

    #[test]
    #[ignore = "Requires a working Windows audio output device"]
    fn audio_transport_restarts_from_zero_or_mouse_checkpoint_after_stop() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = offline_app(directory.path());
        app.engine = Some(Engine::new(AudioSettings::default()).unwrap());
        app.perform(UiAction::Play);
        std::thread::sleep(Duration::from_millis(80));
        app.perform(UiAction::Stop);
        app.engine.as_ref().unwrap().flush().unwrap();
        assert!(!app.engine.as_ref().unwrap().status().playing);
        assert!(app.position().abs() < 0.001);
        app.perform(UiAction::SetPlaybackStart(28.0));
        app.engine.as_ref().unwrap().flush().unwrap();
        assert!((app.position() - 28.0).abs() < 0.001);
        for _ in 0..2 {
            app.perform(UiAction::Play);
            std::thread::sleep(Duration::from_millis(80));
            assert!(app.position() >= 28.0);
            app.perform(UiAction::Stop);
            app.engine.as_ref().unwrap().flush().unwrap();
            assert!((app.position() - 28.0).abs() < 0.001);
        }
        // Pause holds the visible position; the following Play always restarts
        // at the chosen checkpoint instead of accumulating elapsed beats.
        for _ in 0..4 {
            app.perform(UiAction::Play);
            std::thread::sleep(Duration::from_millis(100));
            app.perform(UiAction::Pause);
            app.engine.as_ref().unwrap().flush().unwrap();
            assert!((28.0..28.5).contains(&app.position()), "{}", app.position());
        }
        app.perform(UiAction::SetPlaybackStart(0.0));
        app.engine.as_ref().unwrap().flush().unwrap();
        assert!(app.position().abs() < 0.001);
    }
}
