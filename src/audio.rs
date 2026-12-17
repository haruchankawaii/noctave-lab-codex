//! CPAL callbacks exchange frames with SPSC rings; ASIO mixes dry input directly.
//! Disk and plug-in work live on workers.
use crate::drums::DrumSynth;
#[cfg(test)]
use crate::dsp::EffectChain;
use crate::midi_expression::{self, MidiControl, MidiControlPoint};
use crate::model::{AudioInputSource, ClipContent, Project, Track, TrackKind, WaveData, load_wave};
use crate::plugins::{ParameterInfo, PluginDescriptor, isolation::HostedInstrument as PluginInstrument, PluginNoteEvent};
use crate::routing::MixerNode;
use crate::synth::{NativeInstrument, NativeSynth};
use crate::tempo::TempoTimeline;
use audio_effects::AudioRack;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use crossbeam_channel::{Receiver, Sender, bounded, unbounded};
use rtrb::RingBuffer;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use uuid::Uuid;

const BLOCK: usize = 128;
#[path = "audio_effects.rs"]
mod audio_effects;
#[path = "audio_effect_control.rs"]
mod effect_control;
#[path = "audio_effect_graph.rs"]
mod effect_graph;
#[path = "audio_routing.rs"]
mod routed_audio;
#[path = "audio_frozen_instrument.rs"]
mod frozen_instrument;
pub(crate) use frozen_instrument::render as render_frozen_instrument_outputs;
#[path = "audio_routed_export.rs"]
mod routed_export;
pub use routed_export::{render_routed_stems_with_cancel, routed_stem_nodes};
#[cfg(test)]
#[path = "audio_routed_render_tests.rs"]
mod routed_render_tests;
// A continuous MIDI/controller burst must yield to backing audio. Commands
// remain FIFO and are retained in the channel for the following render turn.
const COMMANDS_PER_RENDER_TURN: usize = 32;
// ASIO4ALL can deliver several short callbacks in a burst after a ~18 ms
// scheduling gap. Eight periods keep those bursts supplied without changing
// the device period or the dry microphone path.
const ASIO_AUTO_PLAYBACK_PERIODS: usize = 8;
// Spitfire loads sample content asynchronously after a saved preset is applied.
// Its VST3 class, rather than its editable display name, identifies the source.
const BBC_SYMPHONY_CLASS: &str = "56535453616E746262632073796D7068";

fn is_bbc_track(track: &Track) -> bool {
    track
        .plugin
        .as_ref()
        .is_some_and(|plugin| plugin.class_id.eq_ignore_ascii_case(BBC_SYMPHONY_CLASS))
}
#[cfg(test)]
#[path = "audio_bbc_multi_tests.rs"]
mod bbc_multi_tests;
#[path = "audio_monitor.rs"]
mod callback_monitoring;
#[path = "audio_chord_preview.rs"]
mod chord_map_audition;
#[path = "audio_direct.rs"]
mod direct_monitoring;
#[cfg(test)]
#[path = "audio_external_drums_tests.rs"]
mod external_drums_tests;
#[path = "audio_input.rs"]
mod input_processing;
#[path = "audio_instrument_startup.rs"]
mod instrument_startup;
#[path = "audio_native_preview.rs"]
mod native_audition;
#[cfg(test)]
#[path = "audio_recording_mode_tests.rs"]
mod recording_mode_tests;
#[path = "audio_priority.rs"]
mod render_priority;
#[path = "audio_tuner.rs"]
mod tuner_input;
use input_processing::{AtomicInputSettings, AtomicMonitorMatrix, InputProcessor, MonitorInput};
pub use input_processing::{
    AudioRecordingPreview, InputChannel, InputMode, InputProcessingSettings, WaveformPeak,
};
// VST3 note ids keep timeline voices independent from live input/audition.
// The maximum project note count is far below this reserved live range.
const LIVE_NOTE_BASE: i32 = 1 << 30;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AudioBackend {
    #[default]
    System,
    Asio,
}
impl AudioBackend {
    pub fn label(self) -> &'static str {
        match self {
            Self::System => "WASAPI",
            Self::Asio => "ASIO",
        }
    }
    fn host(self) -> Result<cpal::Host, String> {
        match self {
            Self::System => Ok(cpal::default_host()),
            Self::Asio => {
                #[cfg(windows)]
                {
                    cpal::host_from_id(cpal::HostId::Asio).map_err(|e| e.to_string())
                }
                #[cfg(not(windows))]
                {
                    Err("ASIO is available on Windows only".into())
                }
            }
        }
    }
}
fn enabled() -> bool {
    true
}
fn stereo_pair() -> [u16; 2] {
    [0, 1]
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AudioSettings {
    #[serde(default)]
    pub backend: AudioBackend,
    #[serde(default = "enabled")]
    pub raw_input: bool,
    #[serde(default = "enabled")]
    pub low_latency: bool,
    #[serde(default = "stereo_pair")]
    pub input_pair: [u16; 2],
    #[serde(default = "stereo_pair")]
    pub output_pair: [u16; 2],
    pub input_device: Option<String>,
    pub output_device: Option<String>,
    pub sample_rate: u32,
    pub buffer_size: u32,
    /// Manual residual correction for future audio take placement; positive moves earlier.
    #[serde(default)]
    pub recording_offset_ms: f64,
    /// Backing render headroom in output packet quanta (at least one render block).
    /// Zero selects two buffers for WASAPI and eight periods for ASIO. WASAPI
    /// uses the larger of its actual endpoint packet and engine period. Dry monitoring
    /// bypasses this queue; live instruments and wet monitoring use it.
    #[serde(default)]
    pub playback_buffer_periods: u32,
    /// Opt-in runtime bypass of latency-heavy effects while any track is armed.
    #[serde(default)]
    pub auto_low_latency_recording: bool,
    #[serde(default)]
    pub input_processing: InputProcessingSettings,
}
impl Default for AudioSettings {
    fn default() -> Self {
        Self {
            backend: AudioBackend::System,
            raw_input: true,
            low_latency: true,
            input_pair: stereo_pair(),
            output_pair: stereo_pair(),
            input_device: None,
            output_device: None,
            sample_rate: 48000,
            buffer_size: 256,
            recording_offset_ms: 0.0,
            playback_buffer_periods: 0,
            auto_low_latency_recording: false,
            input_processing: InputProcessingSettings::default(),
        }
    }
}

pub const MAX_METER_TRACKS: usize = 128;
pub const MAX_METER_BUSES: usize = crate::routing::MAX_BUSES;

#[derive(Default)]
struct AtomicMeterSlot {
    seq: AtomicU64,
    id_hi: AtomicU64,
    id_lo: AtomicU64,
    left: AtomicU32,
    right: AtomicU32,
}

impl AtomicMeterSlot {
    fn store(&self, id: Uuid, peaks: [f32; 2]) {
        let (hi, lo) = id.as_u64_pair();
        let l = if peaks[0].is_finite() {
            peaks[0].clamp(0.0, 4.0)
        } else {
            0.0
        };
        let r = if peaks[1].is_finite() {
            peaks[1].clamp(0.0, 4.0)
        } else {
            0.0
        };
        let base = self.seq.load(Ordering::Relaxed) & !1;
        self.seq.store(base.wrapping_add(1), Ordering::Release);
        std::sync::atomic::fence(Ordering::Release);
        self.id_hi.store(hi, Ordering::Relaxed);
        self.id_lo.store(lo, Ordering::Relaxed);
        self.left.store(l.to_bits(), Ordering::Relaxed);
        self.right.store(r.to_bits(), Ordering::Relaxed);
        std::sync::atomic::fence(Ordering::Release);
        self.seq.store(base.wrapping_add(2), Ordering::Release);
    }

    fn clear(&self) {
        if self.id_hi.load(Ordering::Relaxed) == 0 && self.id_lo.load(Ordering::Relaxed) == 0 {
            return;
        }
        let base = self.seq.load(Ordering::Relaxed) & !1;
        self.seq.store(base.wrapping_add(1), Ordering::Release);
        std::sync::atomic::fence(Ordering::Release);
        self.id_hi.store(0, Ordering::Relaxed);
        self.id_lo.store(0, Ordering::Relaxed);
        self.left.store(0, Ordering::Relaxed);
        self.right.store(0, Ordering::Relaxed);
        std::sync::atomic::fence(Ordering::Release);
        self.seq.store(base.wrapping_add(2), Ordering::Release);
    }

    fn load(&self) -> Option<(Uuid, [f32; 2])> {
        for _ in 0..4 {
            let s1 = self.seq.load(Ordering::Acquire);
            if s1 & 1 != 0 {
                std::hint::spin_loop();
                continue;
            }
            let hi = self.id_hi.load(Ordering::Relaxed);
            let lo = self.id_lo.load(Ordering::Relaxed);
            let l = f32::from_bits(self.left.load(Ordering::Relaxed));
            let r = f32::from_bits(self.right.load(Ordering::Relaxed));
            std::sync::atomic::fence(Ordering::Acquire);
            let s2 = self.seq.load(Ordering::Acquire);
            if s1 == s2 {
                if hi == 0 && lo == 0 {
                    return None;
                }
                if l.is_finite() && r.is_finite() {
                    return Some((Uuid::from_u64_pair(hi, lo), [l, r]));
                }
                return None;
            }
        }
        None
    }
}

struct AtomicMeterBank<const N: usize>([AtomicMeterSlot; N]);

impl<const N: usize> Default for AtomicMeterBank<N> {
    fn default() -> Self {
        Self(std::array::from_fn(|_| AtomicMeterSlot::default()))
    }
}

fn smooth_meter_peak(prev: [f32; 2], block_peak: [f32; 2], frames: usize, rate: u32) -> [f32; 2] {
    let dt = frames as f32 / rate.max(1) as f32;
    let decay = (-dt / 0.14_f32).exp();
    std::array::from_fn(|ch| {
        let peak = if block_peak[ch].is_finite() {
            block_peak[ch].abs()
        } else {
            0.0
        };
        let held = (prev[ch] * decay).max(peak);
        if held < 1e-4 { 0.0 } else { held }
    })
}

struct MonitorFoldDown {
    mix: f32,
    step: f32,
}

impl MonitorFoldDown {
    fn new(rate: u32) -> Self {
        Self { mix: 0.0, step: 1.0 / (rate as f32 * 0.005).max(1.0) }
    }

    fn process(&mut self, frame: [f32; 2], mono: bool) -> [f32; 2] {
        self.mix = if mono { (self.mix + self.step).min(1.0) } else { (self.mix - self.step).max(0.0) };
        if self.mix == 0.0 {
            return frame;
        }
        let center = (frame[0] + frame[1]) * 0.5;
        if self.mix == 1.0 {
            [center; 2]
        } else {
            frame.map(|sample| sample + self.mix * (center - sample))
        }
    }
}

#[test]
fn monitor_fold_down_averages_stereo_and_returns_to_bit_exact_stereo() {
    let mut monitor = MonitorFoldDown::new(48_000);
    let stereo = [0.8, -0.2];
    assert_eq!(monitor.process(stereo, false), stereo);
    let transition = monitor.process(stereo, true);
    assert!(transition[0] < stereo[0] && transition[1] > stereo[1]);
    for _ in 0..240 {
        monitor.process(stereo, true);
    }
    assert_eq!(monitor.process(stereo, true), [0.3; 2]);
    assert_eq!(monitor.process([0.5, -0.5], true), [0.0; 2]);
    for _ in 0..241 {
        monitor.process(stereo, false);
    }
    assert_eq!(monitor.process(stereo, false), stereo);
}

#[derive(Default)]
struct Shared {
    #[cfg(test)]
    loopback_clock_origin: Option<std::time::Instant>,
    channel_meters_active: AtomicBool,
    track_meters: AtomicMeterBank<MAX_METER_TRACKS>,
    bus_meters: AtomicMeterBank<MAX_METER_BUSES>,
    running: AtomicBool,
    playing: AtomicBool,
    recording: AtomicBool,
    count_in_beats_remaining: AtomicU64,
    // Zero is idle; positive values are the current chord path index plus one.
    chord_map_preview_index: AtomicU32,
    // The sole sender lives outside the render worker. Closing can drain and
    // finalize a take even when a third-party DSP call never returns.
    recording_sender: Mutex<Option<RecordingSink>>,
    position: AtomicU64,
    input_peak: AtomicU32,
    input_raw_peak: AtomicU32,
    input_peak_channels: [AtomicU32; 2],
    input_channels: AtomicU32,
    input_channel_available: AtomicBool,
    input_buffer_frames: AtomicU32,
    input_capture_age_ns: AtomicU64,
    monitor_buffer_frames: AtomicU32,
    monitor_rebuffers: AtomicU64,
    monitor_direct_active: AtomicBool,
    wet_monitoring: AtomicBool,
    wet_monitor_buffer_frames: AtomicU32,
    wet_monitor_capture_age_ns: AtomicU64,
    wet_monitor_rebuffers: AtomicU64,
    monitor_effect_latency_frames: AtomicU32,
    output_target_frames: AtomicU32,
    output_buffer_periods: AtomicU32,
    auto_low_latency_recording: AtomicBool,
    recording_mode: Mutex<crate::recording_mode::RecordingModePlan>,
    monitor_revision: AtomicU64,
    monitor_route_write: Mutex<()>,
    monitor_route_revision: AtomicU64,
    worker_monitor_mask: AtomicU32,
    output_frames_consumed: AtomicU64,
    monitor_direct_block_until: [AtomicU64; 2],
    recording_preview: Mutex<Option<AudioRecordingPreview>>,
    recording_previews: Mutex<Vec<AudioRecordingPreview>>,
    output_peak: AtomicU32,
    output_peak_left: AtomicU32,
    output_peak_right: AtomicU32,
    output_buffer_frames: AtomicU32,
    output_latency_ns: AtomicU64,
    underruns: AtomicU64,
    input_drops: AtomicU64,
    direct_monitor: AtomicBool,
    monitor_mono: AtomicBool,
    asio_clock: AtomicBool,
    input_engine_period: AtomicU32,
    output_engine_period: AtomicU32,
    output_max_callback_frames: AtomicU32,
    backing_expected: AtomicBool,
    direct_monitor_underruns: AtomicU64,
    driver_input_latency_frames: AtomicU32,
    driver_output_latency_frames: AtomicU32,
    monitor_matrix: AtomicMonitorMatrix,
    monitor_project: Mutex<Option<Project>>,
    legacy_input_channel: AtomicU32,
    direct_input_settings: AtomicInputSettings,
    #[cfg(feature = "ui-screenshot")]
    validation_silent: AtomicBool,
    render_thread: std::sync::OnceLock<thread::Thread>,
    queued: AtomicU64,
    #[cfg(test)]
    test_render_max_ns: AtomicU64,
    #[cfg(test)]
    test_render_total_ns: AtomicU64,
    #[cfg(test)]
    test_render_calls: AtomicU64,
    #[cfg(test)]
    test_render_late_calls: AtomicU64,
    #[cfg(test)]
    test_capture_max_ns: AtomicU64,
    #[cfg(test)]
    test_capture_total_ns: AtomicU64,
    #[cfg(test)]
    test_capture_calls: AtomicU64,
    #[cfg(test)]
    test_callback_gap_min_ns: AtomicU64,
    #[cfg(test)]
    test_callback_gap_max_ns: AtomicU64,
    #[cfg(test)]
    test_callback_gap_calls: AtomicU64,
    #[cfg(test)]
    test_callback_fast_calls: AtomicU64,
}
#[derive(Default, Clone)]
pub struct AudioStatus {
    pub recording_mode: crate::recording_mode::RecordingModePlan,
    pub playing: bool,
    pub recording: bool,
    /// Quarter-note beats still to sound before recording starts; zero when idle.
    pub count_in_beats_remaining: f64,
    pub position_beats: f64,
    pub input_peak: f32,
    pub input_raw_peak: f32,
    /// Raw physical channel levels before routing, gain, or noise processing.
    pub input_peak_channels: [f32; 2],
    /// Actual input stream channels exposed by the device driver.
    pub input_channels: u32,
    pub input_channel_available: bool,
    pub input_buffer_frames: u32,
    pub input_engine_period: u32,
    pub output_engine_period: u32,
    pub monitor_buffer_frames: u32,
    pub monitor_rebuffers: u64,
    pub output_queue_frames: u32,
    pub output_target_frames: u32,
    /// Audible audio input routes; dry and effects paths may coexist on
    /// independent physical channels.
    pub monitoring_active: bool,
    pub wet_monitoring: bool,
    pub monitor_effect_latency_frames: u32,
    /// Estimate from capture timestamps, software queue, and output driver timestamps.
    pub estimated_monitor_latency_ms: f64,
    pub recording_preview: Option<AudioRecordingPreview>,
    pub recording_previews: Vec<AudioRecordingPreview>,
    pub output_peak: f32,
    pub output_peak_left: f32,
    pub output_peak_right: f32,
    pub channel_peaks: HashMap<Uuid, [f32; 2]>,
    pub output_buffer_frames: u32,
    pub underruns: u64,
    pub input_drops: u64,
    pub direct_monitor: bool,
    pub direct_monitor_underruns: u64,
    pub capture_diagnostics: Option<crate::windows_audio::WindowsStreamDiagnostics>,
    pub playback_diagnostics: Option<crate::windows_audio::WindowsStreamDiagnostics>,
    /// Independent analysis of the selected raw mapped physical input.
    /// Disabled is None; stale or unavailable capture reports NoInput.
    pub tuner_reading: Option<crate::tuner::TunerReading>,
    /// Current temporary chord audition, independent of transport and tracks.
    pub chord_map_preview_index: Option<usize>,
}
#[derive(Clone, Debug)]
pub struct AudioRecordTarget {
    pub track_id: Uuid,
    pub path: PathBuf,
    pub input_source: AudioInputSource,
}

fn monitor_latency_ms(shared: &Shared, rate: u32, asio_driver_latency: bool) -> f64 {
    if shared.input_channels.load(Ordering::Relaxed) == 0 {
        return 0.0;
    }
    let frames_ms = |frames: u64| frames as f64 / rate.max(1) as f64 * 1000.0;
    let driver_ms = frames_ms(
        u64::from(shared.driver_input_latency_frames.load(Ordering::Relaxed))
            + u64::from(shared.driver_output_latency_frames.load(Ordering::Relaxed)),
    );
    let output_ms = shared.output_latency_ns.load(Ordering::Relaxed) as f64 / 1_000_000.0;
    let dry = if shared.monitor_direct_active.load(Ordering::Relaxed) {
        if asio_driver_latency {
            driver_ms
        } else {
            shared.input_capture_age_ns.load(Ordering::Relaxed) as f64 / 1_000_000.0 + output_ms
        }
    } else {
        0.0
    };
    let wet = if shared.wet_monitoring.load(Ordering::Relaxed) {
        let capture_ms = if asio_driver_latency {
            driver_ms
                + frames_ms(u64::from(
                    shared.wet_monitor_buffer_frames.load(Ordering::Relaxed),
                ))
        } else {
            shared.wet_monitor_capture_age_ns.load(Ordering::Relaxed) as f64 / 1_000_000.0
                + output_ms
        };
        capture_ms
            + frames_ms(
                shared.queued.load(Ordering::Relaxed)
                    + u64::from(shared.monitor_effect_latency_frames.load(Ordering::Relaxed)),
            )
    } else {
        0.0
    };
    dry.max(wet)
}

pub enum EngineEvent {
    Message(String),
    PreviewFinished {
        request: Uuid,
    },
    CountInComplete {
        request: Uuid,
        start_beat: f64,
        /// Estimated audible transport boundary, including queued output frames.
        at: std::time::Instant,
    },
    CountInFailed {
        request: Uuid,
        error: String,
    },
    RecordingComplete {
        track_id: Uuid,
        path: PathBuf,
        start_beat: f64,
        frames: u64,
    },
    RecordingFailed {
        track_id: Uuid,
        error: String,
    },
    Parameters {
        track_id: Uuid,
        values: Vec<ParameterInfo>,
    },
    PluginState {
        track_id: Uuid,
        reference: crate::model::PluginRef,
        state: Vec<u8>,
    },
    /// Sent only after the worker has built the instrument and can accept MIDI/editor requests.
    InstrumentReady {
        track_id: Uuid,
        path: String,
        class_id: String,
        outputs: Vec<crate::plugins::InstrumentOutputPort>,
    },
    InstrumentFailed {
        track_id: Uuid,
        path: String,
        class_id: String,
        error: String,
    },
    /// Native window status polled without a controller-thread call.
    EditorState {
        track_id: Uuid,
        open: bool,
    },
    StateSnapshotComplete(Result<(), String>),
    EffectParameters {
        project_id: Uuid,
        target: crate::routing::EffectTarget,
        instance_id: Uuid,
        reference: crate::model::PluginRef,
        values: Vec<ParameterInfo>,
        sidechain_supported: bool,
        editor_open: bool,
    },
    EffectEditorState {
        project_id: Uuid,
        target: crate::routing::EffectTarget,
        instance_id: Uuid,
        reference: crate::model::PluginRef,
        open: bool,
    },
    EffectPluginState {
        project_id: Uuid,
        target: crate::routing::EffectTarget,
        instance_id: Uuid,
        reference: crate::model::PluginRef,
        state: Vec<u8>,
    },
    LoopbackMeasured(Uuid, Result<crate::recording_timing::LoopbackMeasurement, String>),
}
enum Command {
    Effect(effect_control::EffectCommand),
    Project(Project, PathBuf, u64),
    RetryFailedInstrument(Uuid),
    Preview {
        request: Uuid,
        project: Project,
        directory: PathBuf,
        start: f64,
        end: f64,
    },
    ChordMapPreview(Box<chord_map_audition::ChordPreview>),
    StopChordMapPreview,
    NativePreview(Box<native_audition::NativePreview>),
    StopNativePreview,
    SamplePreview {
        request: Uuid,
        audio: crate::reference_audition::SampleAudition,
    },
    ReferenceSide(Uuid, crate::reference_audition::ReferenceSide),
    #[cfg(test)]
    ProbeNativePreview(Sender<native_audition::OriginalSnapshot>),
    Play,
    CountIn(Uuid, f64),
    #[cfg(test)]
    CountInRecord {
        request: Uuid,
        beats: f64,
        track: Uuid,
        path: PathBuf,
        start: f64,
    },
    CountInRecordMany {
        request: Uuid,
        beats: f64,
        targets: Vec<AudioRecordTarget>,
        start: f64,
    },
    RecordMany(Vec<AudioRecordTarget>, f64),
    Stop,
    Pause(f64),
    InputProcessing(InputProcessingSettings),
    Seek(f64),
    Panic,
    Note(Uuid, u8, f32, bool),
    AuditionNote(Uuid, u8, f32),
    Controller(Uuid, u8, u8),
    Bend(Uuid, u16),
    Metronome(bool),
    OpenEditor(Uuid),
    CloseEditor(Uuid),
    Parameter(Uuid, u32, f64),
    GetParameters(Uuid),
    GetState,
    GetEffectState(Uuid),
    GetInstrumentState(Uuid),
    #[cfg(test)]
    Record(Uuid, PathBuf, f64),
    StopRecord(std::time::Instant),
    MidiRecordingTracks(HashSet<Uuid>),
    StartLoopbackTest(Uuid),
    CancelLoopbackTest(Uuid),
    Barrier(Sender<()>),
    #[cfg(feature = "ui-screenshot")]
    StallForValidation(Duration),
    Shutdown,
}

pub struct Engine {
    commands: Sender<Command>,
    pub events: Receiver<EngineEvent>,
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
    tuner: tuner_input::TunerRuntime,
    _output: cpal::Stream,
    _input: Option<cpal::Stream>,
    pub settings: AudioSettings,
    pub output_name: String,
    pub input_name: Option<String>,
    pub input_channel_names: Vec<String>,
    pub output_channel_names: Vec<String>,
    pub supported_sample_rates: Vec<u32>,
    asio_latency_frames: Option<u32>,
    control_device: cpal::Device,
}

#[derive(Clone, Copy)]
struct CapturedFrame {
    samples: [f32; 2],
    at: std::time::Instant,
    source_key: u32,
}

fn input_source_key(settings: InputProcessingSettings) -> u32 {
    (settings.mode as u32) << 8
}

fn physical_processing(mut settings: InputProcessingSettings) -> InputProcessingSettings {
    settings.channel = InputChannel::Stereo;
    settings
}
fn source_from_channel(channel: InputChannel) -> AudioInputSource {
    match channel {
        InputChannel::Stereo => AudioInputSource::Stereo,
        InputChannel::Mono1 => AudioInputSource::Mono1,
        InputChannel::Mono2 => AudioInputSource::Mono2,
    }
}
fn legacy_source(shared: &Shared) -> AudioInputSource {
    match shared.legacy_input_channel.load(Ordering::Relaxed) {
        1 => AudioInputSource::Mono1,
        2 => AudioInputSource::Mono2,
        _ => AudioInputSource::Stereo,
    }
}

pub fn device_names() -> (Vec<String>, Vec<String>) {
    device_names_for_backend(AudioBackend::System).unwrap_or_default()
}
pub fn device_names_for_backend(
    backend: AudioBackend,
) -> Result<(Vec<String>, Vec<String>), String> {
    if backend == AudioBackend::Asio {
        let names = crate::asio_audio::driver_names()?;
        return Ok((names.clone(), names));
    }
    let host = backend.host()?;
    let inputs = host
        .input_devices()
        .map(|d| d.filter_map(|d| d.name().ok()).collect())
        .unwrap_or_default();
    let outputs = host
        .output_devices()
        .map(|d| d.filter_map(|d| d.name().ok()).collect())
        .unwrap_or_default();
    Ok((inputs, outputs))
}
pub fn asio_control_device(name: &Option<String>) -> Result<cpal::Device, String> {
    let host = AudioBackend::Asio.host()?;
    select_device(&host, name, false)
}
fn select_device(
    host: &cpal::Host,
    name: &Option<String>,
    input: bool,
) -> Result<cpal::Device, String> {
    #[cfg(windows)]
    if let cpal::platform::HostInner::Asio(asio) = host.as_inner() {
        let selected = name
            .clone()
            .or_else(|| asio.driver_names().into_iter().next())
            .ok_or_else(|| "No ASIO driver installed".to_owned())?;
        return asio
            .device_from_name(&selected)
            .map(Into::into)
            .map_err(|error| error.to_string());
    }
    if let Some(name) = name {
        let devices = if input {
            host.input_devices()
        } else {
            host.output_devices()
        }
        .map_err(|e| e.to_string())?;
        return devices
            .into_iter()
            .find(|d| d.name().ok().as_ref() == Some(name))
            .ok_or_else(|| format!("Audio device unavailable: {name}"));
    }
    (if input {
        host.default_input_device()
    } else {
        host.default_output_device()
    })
    .ok_or_else(|| format!("No {} device", if input { "input" } else { "output" }))
}
fn stream_config(
    device: &cpal::Device,
    settings: &AudioSettings,
    input: bool,
) -> Result<(cpal::StreamConfig, cpal::SampleFormat), String> {
    let ranges: Vec<cpal::SupportedStreamConfigRange> = if input {
        device
            .supported_input_configs()
            .map_err(|e| e.to_string())?
            .collect()
    } else {
        device
            .supported_output_configs()
            .map_err(|e| e.to_string())?
            .collect()
    };
    let range = ranges
        .into_iter()
        .filter(|r| {
            r.min_sample_rate().0 <= settings.sample_rate
                && r.max_sample_rate().0 >= settings.sample_rate
        })
        .min_by_key(|r| {
            (
                if settings.backend == AudioBackend::Asio {
                    u16::MAX - r.channels()
                } else {
                    r.channels().abs_diff(2)
                },
                if r.sample_format() == cpal::SampleFormat::F32 {
                    0
                } else {
                    1
                },
            )
        })
        .ok_or_else(|| {
            format!(
                "Device does not support {} Hz; choose another sample rate",
                settings.sample_rate
            )
        })?;
    let buffer = match range.buffer_size() {
        cpal::SupportedBufferSize::Range { min, max } => {
            cpal::BufferSize::Fixed(settings.buffer_size.clamp(*min, *max))
        }
        cpal::SupportedBufferSize::Unknown => cpal::BufferSize::Default,
    };
    Ok((
        cpal::StreamConfig {
            channels: range.channels(),
            sample_rate: cpal::SampleRate(settings.sample_rate),
            buffer_size: buffer,
        },
        range.sample_format(),
    ))
}

fn common_sample_rates(
    output: &[cpal::SupportedStreamConfigRange],
    input: Option<&[cpal::SupportedStreamConfigRange]>,
) -> Vec<u32> {
    [44100, 48000, 88200, 96000]
        .into_iter()
        .filter(|rate| {
            let supports = |ranges: &[cpal::SupportedStreamConfigRange]| {
                ranges.iter().any(|range| {
                    range.channels() > 0
                        && range.min_sample_rate().0 <= *rate
                        && range.max_sample_rate().0 >= *rate
                })
            };
            supports(output) && input.is_none_or(supports)
        })
        .collect()
}

fn negotiated_sample_rate(requested: u32, supported: &[u32]) -> Result<u32, String> {
    if supported.contains(&requested) {
        return Ok(requested);
    }
    supported.iter().copied().find(|rate| *rate == 48000)
        .or_else(|| supported.first().copied())
        .ok_or_else(|| "Selected input and output have no common supported sample rate. Choose matching devices or configure the ASIO hardware in its control panel.".into())
}

impl Engine {
    pub fn new(mut settings: AudioSettings) -> Result<Self, String> {
        // Some drivers request a full SDK reset when the requested rate differs
        // from their saved rate. Recreate the driver once at that actual rate
        // instead of returning an engine the UI would immediately have to stop.
        for _ in 0..2 {
            let engine = Self::open_once(settings)?;
            if !crate::asio_audio::needs_restart(&engine.control_device) {
                return Ok(engine);
            }
            settings = engine.settings.clone();
            drop(engine);
        }
        Err("ASIO repeatedly requested a reset while opening. Check the hardware selection in its control panel and Apply again.".into())
    }

    fn open_once(mut settings: AudioSettings) -> Result<Self, String> {
        if ![44100, 48000, 88200, 96000].contains(&settings.sample_rate) {
            return Err("Unsupported application sample rate".into());
        }
        let playback_periods =
            playback_queue_periods(settings.backend, settings.playback_buffer_periods)?;
        crate::recording_timing::validate_offset(settings.recording_offset_ms)?;
        let host = settings.backend.host()?;
        let mut output = select_device(&host, &settings.output_device, false)?;
        crate::windows_audio::configure_device(&mut output, false, settings.low_latency)?;
        let output_name = output.name().unwrap_or_else(|_| "Output".into());
        let mut input_device = if settings.backend == AudioBackend::Asio {
            if settings.input_device.is_some() && settings.input_device != settings.output_device {
                return Err("ASIO input and output must use the same driver".into());
            }
            Some(output.clone())
        } else {
            match select_device(&host, &settings.input_device, true) {
                Ok(input) => Some(input),
                Err(error) if settings.input_device.is_some() => return Err(error),
                Err(_) => None,
            }
        };
        if let Some(input) = &mut input_device {
            crate::windows_audio::configure_device(
                input,
                settings.raw_input,
                settings.low_latency,
            )?;
        }
        let output_ranges = output
            .supported_output_configs()
            .map_err(|error| format!("Output format query failed: {error}"))?
            .collect::<Vec<_>>();
        let input_ranges = input_device
            .as_ref()
            .map(|input| {
                input
                    .supported_input_configs()
                    .map(|ranges| ranges.collect::<Vec<_>>())
                    .map_err(|error| format!("Input format query failed: {error}"))
            })
            .transpose()?;
        let supported_sample_rates = common_sample_rates(&output_ranges, input_ranges.as_deref());
        settings.sample_rate =
            negotiated_sample_rate(settings.sample_rate, &supported_sample_rates)?;
        let (mut input_channel_names, mut output_channel_names) =
            crate::asio_audio::channel_names(&output).unwrap_or_default();
        let (config, format) = stream_config(&output, &settings, false)?;
        let initial_period = match config.buffer_size {
            cpal::BufferSize::Fixed(frames) => frames as usize,
            cpal::BufferSize::Default => settings.sample_rate as usize / 100,
        }
        .max(BLOCK);
        // WASAPI may negotiate a larger period than the requested ASIO-sized
        // buffer. Allocate the ring after stream construction reveals that
        // period and the endpoint's maximum callback packet. The consumer is
        // handed off once, before either stream is started.
        let (output_ring_tx, output_ring_rx) = bounded::<rtrb::Consumer<[f32; 2]>>(1);
        let (mut input_producer, input_consumer) =
            RingBuffer::<CapturedFrame>::new(settings.sample_rate as usize * 2);
        let (mut direct_producer, mut direct_consumer) = RingBuffer::<CapturedFrame>::new(
            (settings.sample_rate as usize / 10).max(initial_period * 4),
        );
        let shared = Arc::new(Shared::default());
        shared.direct_monitor.store(true, Ordering::Relaxed);
        shared
            .auto_low_latency_recording
            .store(settings.auto_low_latency_recording, Ordering::Relaxed);
        shared
            .asio_clock
            .store(settings.backend == AudioBackend::Asio, Ordering::Relaxed);
        shared
            .output_engine_period
            .store(initial_period as u32, Ordering::Relaxed);
        shared
            .direct_input_settings
            .store(physical_processing(settings.input_processing));
        let output_pair = settings.output_pair.map(usize::from);
        if output_pair
            .iter()
            .any(|index| *index >= config.channels as usize)
            && config.channels > 1
        {
            return Err("Selected output channels are unavailable; open ASIO control panel or choose another channel pair".into());
        }
        if output_channel_names.is_empty() {
            output_channel_names = (0..config.channels)
                .map(|index| format!("Output {}", index + 1))
                .collect();
        }
        shared.running.store(true, Ordering::Relaxed);
        shared
            .output_buffer_periods
            .store(playback_periods as u32, Ordering::Relaxed);
        let (commands, receiver) = unbounded();
        let (events_tx, events) = unbounded();
        let output_shared = shared.clone();
        let channels = config.channels as usize;
        let output_rate = config.sample_rate.0;
        shared
            .legacy_input_channel
            .store(settings.input_processing.channel as u32, Ordering::Relaxed);
        let initial_source_key = input_source_key(settings.input_processing);
        macro_rules! output_stream {
            ($sample:ty) => {{
                let error_tx = events_tx.clone();
                let mut clock_monitor = callback_monitoring::CallbackMonitor::new(
                    output_rate,
                    output_rate as usize / 10,
                );
                let mut monitor_source_key = initial_source_key;
                let mut mono_monitor = MonitorFoldDown::new(output_rate);
                let mut monitor_matrix = [[0.0; 2]; 2];
                let mut monitor_route_revision = u64::MAX;
                let mut reported_monitor_rebuffers = 0;
                let mut consumer = None;
                #[cfg(test)]
                let mut previous_callback: Option<std::time::Instant> = None;
                output.build_output_stream(
                    &config,
                    move |data: &mut [$sample], info: &cpal::OutputCallbackInfo| {
                        if consumer.is_none() {
                            consumer = output_ring_rx.try_recv().ok();
                        }
                        let Some(consumer) = consumer.as_mut() else {
                            data.fill(<$sample as cpal::FromSample<f32>>::from_sample_(0.0));
                            return;
                        };
                        #[cfg(test)]
                        {
                            let now = std::time::Instant::now();
                            if let Some(previous) = previous_callback.replace(now) {
                                let gap = now
                                    .duration_since(previous)
                                    .as_nanos()
                                    .min(u64::MAX as u128) as u64;
                                output_shared
                                    .test_callback_gap_min_ns
                                    .fetch_min(gap, Ordering::Relaxed);
                                output_shared
                                    .test_callback_gap_max_ns
                                    .fetch_max(gap, Ordering::Relaxed);
                                output_shared
                                    .test_callback_gap_calls
                                    .fetch_add(1, Ordering::Relaxed);
                                if gap <= 100_000 {
                                    output_shared
                                        .test_callback_fast_calls
                                        .fetch_add(1, Ordering::Relaxed);
                                }
                            }
                        }
                        let timestamp = info.timestamp();
                        let mut latency = timestamp
                            .playback
                            .duration_since(&timestamp.callback)
                            .unwrap_or_default();
                        let driver_frames = output_shared
                            .driver_output_latency_frames
                            .load(Ordering::Relaxed);
                        if driver_frames > 0 {
                            latency =
                                Duration::from_secs_f64(driver_frames as f64 / output_rate as f64);
                        }
                        output_shared.output_latency_ns.store(
                            latency.as_nanos().min(u64::MAX as u128) as u64,
                            Ordering::Relaxed,
                        );
                        output_shared
                            .output_buffer_frames
                            .store((data.len() / channels) as u32, Ordering::Relaxed);
                        let mut peak = 0.0_f32;
                        let mut left_peak = 0.0_f32;
                        let mut right_peak = 0.0_f32;
                        let mut missed = false;
                        let direct = output_shared.direct_monitor.load(Ordering::Relaxed);
                        let mono = output_shared.monitor_mono.load(Ordering::Relaxed);
                        let asio_clock = output_shared.asio_clock.load(Ordering::Relaxed);
                        if asio_clock {
                            output_shared
                                .output_engine_period
                                .store((data.len() / channels) as u32, Ordering::Relaxed);
                        }
                        if let Some(settings) = output_shared.direct_input_settings.snapshot() {
                            monitor_source_key = input_source_key(settings);
                        }
                        let mut monitor_missed = false;
                        let consumed = output_shared.output_frames_consumed.load(Ordering::SeqCst);
                        if direct && asio_clock {
                            // One ASIO device supplies both callbacks in this cycle. Keep
                            // the matching current packet after startup/pause, never old audio.
                            direct_monitoring::prepare_packet(
                                &mut direct_consumer,
                                data.len() / channels,
                            );
                        } else if direct {
                            clock_monitor.set_source_key(monitor_source_key);
                            clock_monitor.prepare(
                                &mut direct_consumer,
                                data.len() / channels,
                                output_shared.input_engine_period.load(Ordering::Relaxed) as usize,
                                output_shared.output_engine_period.load(Ordering::Relaxed) as usize,
                            );
                        }
                        for (index, frame) in data.chunks_mut(channels).enumerate() {
                            let mut sample = consumer.pop().unwrap_or_else(|_| {
                                missed = true;
                                [0.0; 2]
                            });
                            refresh_monitor_matrix(
                                &output_shared,
                                &mut monitor_route_revision,
                                &mut monitor_matrix,
                            );
                            let current_matrix = monitor_matrix_at_frame(
                                &output_shared,
                                monitor_matrix,
                                consumed.saturating_add(index as u64),
                            );
                            if direct && asio_clock {
                                match direct_consumer.pop() {
                                    Ok(input) if input.source_key == monitor_source_key => {
                                        sample = direct_monitoring::mix_matrix(
                                            sample,
                                            input.samples,
                                            current_matrix,
                                        );
                                    }
                                    Ok(_) => {}
                                    Err(_) => {
                                        monitor_missed |=
                                            output_shared.input_channels.load(Ordering::Relaxed)
                                                > 0;
                                    }
                                }
                                sample = sample.map(|value| value.clamp(-1.0, 1.0));
                            } else if direct {
                                let input = clock_monitor.next_frame();
                                sample =
                                    direct_monitoring::mix_matrix(sample, input, current_matrix);
                            }
                            let sample = mono_monitor.process(sample, mono);
                            peak = peak.max(sample[0].abs()).max(sample[1].abs());
                            left_peak = left_peak.max(sample[0].abs());
                            right_peak = right_peak.max(sample[1].abs());
                            for (ch, dst) in frame.iter_mut().enumerate() {
                                let value = if channels == 1 {
                                    (sample[0] + sample[1]) * 0.5
                                } else {
                                    if ch == output_pair[0] {
                                        sample[0]
                                    } else if ch == output_pair[1] {
                                        sample[1]
                                    } else {
                                        0.0
                                    }
                                };
                                // Native monitor validation measures the real
                                // input/output path while keeping headphones
                                // silent. Meters above retain the premute signal.
                                #[cfg(feature = "ui-screenshot")]
                                let value =
                                    if output_shared.validation_silent.load(Ordering::SeqCst) {
                                        0.0
                                    } else {
                                        value
                                    };
                                *dst = <$sample as cpal::FromSample<f32>>::from_sample_(value);
                            }
                        }
                        output_shared
                            .output_frames_consumed
                            .fetch_add((data.len() / channels) as u64, Ordering::SeqCst);
                        if missed && output_shared.backing_expected.load(Ordering::Relaxed) {
                            output_shared.underruns.fetch_add(1, Ordering::Relaxed);
                        }
                        if monitor_missed {
                            output_shared
                                .direct_monitor_underruns
                                .fetch_add(1, Ordering::Relaxed);
                        }
                        if direct && !asio_clock {
                            output_shared
                                .monitor_buffer_frames
                                .store(clock_monitor.queued_frames() as u32, Ordering::Relaxed);
                            output_shared
                                .monitor_rebuffers
                                .store(clock_monitor.rebuffers, Ordering::Relaxed);
                            output_shared.direct_monitor_underruns.fetch_add(
                                clock_monitor
                                    .rebuffers
                                    .saturating_sub(reported_monitor_rebuffers),
                                Ordering::Relaxed,
                            );
                            reported_monitor_rebuffers = clock_monitor.rebuffers;
                            output_shared.input_capture_age_ns.store(
                                clock_monitor.capture_age().as_nanos().min(u64::MAX as u128) as u64,
                                Ordering::Relaxed,
                            );
                        }
                        output_shared
                            .output_peak
                            .store(peak.to_bits(), Ordering::Relaxed);
                        output_shared
                            .output_peak_left
                            .store(left_peak.to_bits(), Ordering::Relaxed);
                        output_shared
                            .output_peak_right
                            .store(right_peak.to_bits(), Ordering::Relaxed);
                        output_shared
                            .queued
                            .store(consumer.slots() as u64, Ordering::Relaxed);
                        if let Some(worker) = output_shared.render_thread.get() {
                            worker.unpark();
                        }
                    },
                    move |e| {
                        let _ =
                            error_tx.send(EngineEvent::Message(format!("Audio output lost: {e}")));
                    },
                    None,
                )
            }};
        }
        let mut input_name = None;
        let mut tuner_runtime = None;
        let input_stream = if let Some(input) = input_device {
            let (input_config, input_format) = stream_config(&input, &settings, true)?;
            input_name = input.name().ok();
            let input_channels = input_config.channels as usize;
            shared
                .input_channels
                .store(input_channels as u32, Ordering::Relaxed);
            shared.input_channel_available.store(
                settings
                    .input_processing
                    .channel
                    .is_available(input_channels as u32),
                Ordering::Relaxed,
            );
            let input_pair = settings.input_pair.map(usize::from);
            if input_pair.iter().any(|index| *index >= input_channels) && input_channels > 1 {
                return Err("Selected input channels are unavailable; open ASIO control panel or choose another channel pair".into());
            }
            if input_channel_names.is_empty() {
                input_channel_names = (0..input_config.channels)
                    .map(|index| format!("Capture channel {}", index + 1))
                    .collect();
            }
            let input_rate = input_config.sample_rate.0;
            let (runtime, mut tuner_tap) = tuner_input::TunerRuntime::new(
                input_rate,
                [
                    input_pair[0] < input_channels,
                    input_channels > 1 && input_pair[1] < input_channels,
                ],
            )?;
            tuner_runtime = Some(runtime);
            let initial_processing = physical_processing(settings.input_processing);
            let input_shared = shared.clone();
            macro_rules! input_stream {
                ($sample:ty) => {{
                    let error_tx = events_tx.clone();
                    let tuner_failure = tuner_tap.failure_flag();
                    let mut direct_processor = InputProcessor::new(input_rate);
                    // Keep both physical slots independent, including a zero
                    // second slot on a genuinely mono device. Per-track routing
                    // happens after capture; global source never duplicates it.
                    direct_processor.set_channels(2);
                    direct_processor.set_settings(initial_processing);
                    let mut capture_source_key = input_source_key(initial_processing);
                    input.build_input_stream(
                        &input_config,
                        move |data: &[$sample], info: &cpal::InputCallbackInfo| {
                            let now = std::time::Instant::now();
                            tuner_tap.begin_callback();
                            let timestamp = info.timestamp();
                            let mut age = timestamp
                                .callback
                                .duration_since(&timestamp.capture)
                                .unwrap_or_default();
                            let driver_frames = input_shared
                                .driver_input_latency_frames
                                .load(Ordering::Relaxed);
                            if driver_frames > 0 {
                                age = Duration::from_secs_f64(
                                    driver_frames as f64 / input_rate as f64,
                                );
                            }
                            let first = now.checked_sub(age).unwrap_or(now);
                            input_shared
                                .input_buffer_frames
                                .store((data.len() / input_channels) as u32, Ordering::Relaxed);
                            if input_shared.asio_clock.load(Ordering::Relaxed) {
                                input_shared
                                    .input_engine_period
                                    .store((data.len() / input_channels) as u32, Ordering::Relaxed);
                            }
                            let mut peaks = [0.0_f32; 2];
                            let direct = input_shared.direct_monitor.load(Ordering::Relaxed);
                            if let Some(settings) = input_shared.direct_input_settings.snapshot() {
                                direct_processor.set_settings(physical_processing(settings));
                                capture_source_key = input_source_key(settings);
                            }
                            for (index, frame) in data.chunks(input_channels).enumerate() {
                                let l = <f32 as cpal::FromSample<$sample>>::from_sample_(
                                    frame[input_pair[0].min(input_channels - 1)],
                                );
                                let r = if input_channels > 1 {
                                    <f32 as cpal::FromSample<$sample>>::from_sample_(
                                        frame[input_pair[1]],
                                    )
                                } else {
                                    0.0
                                };
                                peaks[0] = peaks[0].max(l.abs());
                                peaks[1] = peaks[1].max(r.abs());
                                let at = first
                                    + Duration::from_secs_f64(index as f64 / input_rate as f64);
                                let mut captured_samples = [l, r];
                                tuner_tap.push_raw(captured_samples, at);
                                if direct {
                                    direct_processor
                                        .process(std::slice::from_mut(&mut captured_samples));
                                    if direct_producer
                                        .push(CapturedFrame {
                                            samples: captured_samples,
                                            at,
                                            source_key: capture_source_key,
                                        })
                                        .is_err()
                                    {
                                        input_shared
                                            .direct_monitor_underruns
                                            .fetch_add(1, Ordering::Relaxed);
                                    }
                                }
                                if input_producer
                                    .push(CapturedFrame {
                                        samples: captured_samples,
                                        at,
                                        source_key: capture_source_key,
                                    })
                                    .is_err()
                                {
                                    input_shared.input_drops.fetch_add(1, Ordering::Relaxed);
                                }
                            }
                            input_shared
                                .input_raw_peak
                                .store(peaks[0].max(peaks[1]).to_bits(), Ordering::Relaxed);
                            for (peak, meter) in peaks.iter().zip(&input_shared.input_peak_channels)
                            {
                                meter.store(peak.to_bits(), Ordering::Relaxed);
                            }
                            if let Some(worker) = input_shared.render_thread.get() {
                                worker.unpark();
                            }
                        },
                        move |e| {
                            tuner_failure.mark_input_failed();
                            let _ = error_tx
                                .send(EngineEvent::Message(format!("Audio input lost: {e}")));
                        },
                        None,
                    )
                }};
            }
            Some(
                match input_format {
                    cpal::SampleFormat::F32 => input_stream!(f32),
                    cpal::SampleFormat::I16 => input_stream!(i16),
                    cpal::SampleFormat::U16 => input_stream!(u16),
                    cpal::SampleFormat::I32 => input_stream!(i32),
                    cpal::SampleFormat::I24 => input_stream!(cpal::I24),
                    cpal::SampleFormat::F64 => input_stream!(f64),
                    _ => return Err(format!("Input format {input_format:?} unsupported")),
                }
                .map_err(|e| e.to_string())?,
            )
        } else {
            None
        };
        let tuner = match tuner_runtime {
            Some(runtime) => runtime,
            None => tuner_input::TunerRuntime::new(settings.sample_rate, [false; 2])?.0,
        };
        if let Some(stream) = &input_stream {
            let period = crate::windows_audio::stream_diagnostics(stream)
                .map_or(initial_period as u32, |info| info.period_frames);
            shared.input_engine_period.store(period, Ordering::Relaxed);
        } else {
            shared.direct_monitor.store(false, Ordering::Relaxed);
        }
        let output_stream = match format {
            cpal::SampleFormat::F32 => output_stream!(f32),
            cpal::SampleFormat::I16 => output_stream!(i16),
            cpal::SampleFormat::U16 => output_stream!(u16),
            cpal::SampleFormat::I32 => output_stream!(i32),
            cpal::SampleFormat::I24 => output_stream!(cpal::I24),
            cpal::SampleFormat::F64 => output_stream!(f64),
            _ => return Err(format!("Output format {format:?} unsupported")),
        }
        .map_err(|e| e.to_string())?;
        if let Some(info) = crate::windows_audio::stream_diagnostics(&output_stream) {
            shared
                .output_engine_period
                .store(info.period_frames, Ordering::Relaxed);
            shared
                .output_max_callback_frames
                .store(info.buffer_frames, Ordering::Relaxed);
        }
        let period = shared.output_engine_period.load(Ordering::Relaxed) as usize;
        let max_callback = shared.output_max_callback_frames.load(Ordering::Relaxed) as usize;
        let ring_capacity = output_ring_capacity(period, max_callback, settings.backend);
        let initial_target =
            output_queue_target(period.max(max_callback), ring_capacity, playback_periods);
        let (mut producer, consumer) = RingBuffer::<[f32; 2]>::new(ring_capacity);
        for _ in 0..initial_target {
            producer
                .push([0.0; 2])
                .expect("Initial output target fits the ring");
        }
        output_ring_tx
            .try_send(consumer)
            .map_err(|e| e.to_string())?;
        shared
            .output_target_frames
            .store(initial_target as u32, Ordering::Relaxed);
        let thread_shared = shared.clone();
        let rate = settings.sample_rate;
        let worker = thread::Builder::new()
            .name("daw-render".into())
            .spawn(move || {
                render_worker(
                    receiver,
                    events_tx,
                    thread_shared,
                    &mut producer,
                    input_consumer,
                    rate,
                );
            })
            .map_err(|e| e.to_string())?;
        let initial_processing = settings.input_processing;
        let asio_latency_frames = crate::asio_audio::latencies(&output).map(|(input, output)| {
            shared
                .driver_input_latency_frames
                .store(input as u32, Ordering::Relaxed);
            shared
                .driver_output_latency_frames
                .store(output as u32, Ordering::Relaxed);
            input.saturating_add(output) as u32
        });
        let engine = Self {
            commands,
            events,
            shared,
            thread: Some(worker),
            tuner,
            _output: output_stream,
            _input: input_stream,
            settings,
            output_name,
            input_name,
            input_channel_names,
            output_channel_names,
            supported_sample_rates,
            asio_latency_frames,
            control_device: output,
        };
        engine.set_input_processing(initial_processing);
        // The owning value guarantees worker shutdown if either stream fails to start.
        // Start the renderer first so output can be replenished during input startup.
        if engine.settings.backend == AudioBackend::Asio {
            if let Some(input) = &engine._input {
                input.play().map_err(|e| e.to_string())?;
            }
            engine._output.play().map_err(|e| e.to_string())?;
        } else {
            engine._output.play().map_err(|e| e.to_string())?;
            if let Some(input) = &engine._input {
                input.play().map_err(|e| e.to_string())?;
            }
        }
        Ok(engine)
    }
    pub fn status(&self) -> AudioStatus {
        if crate::asio_audio::pending_changes(&self.control_device)
            & crate::asio_audio::CHANGE_LATENCY
            != 0
        {
            crate::asio_audio::acknowledge_latency_change(&self.control_device);
            if let Some((input, output)) = crate::asio_audio::latencies(&self.control_device) {
                self.shared
                    .driver_input_latency_frames
                    .store(input as u32, Ordering::Relaxed);
                self.shared
                    .driver_output_latency_frames
                    .store(output as u32, Ordering::Relaxed);
            }
        }
        let recording_previews: Vec<_> = self
            .shared
            .recording_previews
            .lock()
            .unwrap()
            .iter()
            .filter(|preview| preview.frames > 0)
            .cloned()
            .collect();
        let recording_preview = recording_previews.first().cloned();
        let input_available = self.shared.input_channels.load(Ordering::Relaxed) > 0;
        let dry = input_available
            && self.shared.direct_monitor.load(Ordering::Relaxed)
            && self.shared.monitor_direct_active.load(Ordering::Relaxed);
        let wet = input_available && self.shared.wet_monitoring.load(Ordering::Relaxed);
        let callback_frames = if self.shared.asio_clock.load(Ordering::Relaxed) {
            0
        } else {
            self.shared.monitor_buffer_frames.load(Ordering::Relaxed)
        };
        let wet_frames = self
            .shared
            .wet_monitor_buffer_frames
            .load(Ordering::Relaxed);
        AudioStatus {
            recording_mode: self.shared.recording_mode.lock().unwrap().clone(),
            playing: self.shared.playing.load(Ordering::Relaxed),
            recording: self.shared.recording.load(Ordering::Relaxed),
            count_in_beats_remaining: f64::from_bits(
                self.shared.count_in_beats_remaining.load(Ordering::Relaxed),
            ),
            position_beats: f64::from_bits(self.shared.position.load(Ordering::Relaxed)),
            input_peak: f32::from_bits(self.shared.input_peak.load(Ordering::Relaxed)),
            input_raw_peak: f32::from_bits(self.shared.input_raw_peak.load(Ordering::Relaxed)),
            input_peak_channels: self
                .shared
                .input_peak_channels
                .each_ref()
                .map(|peak| f32::from_bits(peak.load(Ordering::Relaxed))),
            input_channels: self.shared.input_channels.load(Ordering::Relaxed),
            input_channel_available: self.shared.input_channel_available.load(Ordering::Relaxed),
            input_buffer_frames: self.shared.input_buffer_frames.load(Ordering::Relaxed),
            input_engine_period: self.shared.input_engine_period.load(Ordering::Relaxed),
            output_engine_period: self.shared.output_engine_period.load(Ordering::Relaxed),
            monitor_buffer_frames: (if dry { callback_frames } else { 0 }).max(if wet {
                wet_frames
            } else {
                0
            }),
            monitor_rebuffers: (if self.shared.asio_clock.load(Ordering::Relaxed) {
                self.shared.direct_monitor_underruns.load(Ordering::Relaxed)
            } else {
                self.shared.monitor_rebuffers.load(Ordering::Relaxed)
            })
            .saturating_add(self.shared.wet_monitor_rebuffers.load(Ordering::Relaxed)),
            output_queue_frames: self.shared.queued.load(Ordering::Relaxed) as u32,
            output_target_frames: self.shared.output_target_frames.load(Ordering::Relaxed),
            monitoring_active: dry || wet,
            wet_monitoring: wet,
            monitor_effect_latency_frames: if wet {
                self.shared
                    .monitor_effect_latency_frames
                    .load(Ordering::Relaxed)
            } else {
                0
            },
            estimated_monitor_latency_ms: monitor_latency_ms(
                &self.shared,
                self.settings.sample_rate,
                self.asio_latency_frames.is_some(),
            ),
            recording_preview,
            recording_previews,
            output_peak: f32::from_bits(self.shared.output_peak.load(Ordering::Relaxed)),
            output_peak_left: f32::from_bits(self.shared.output_peak_left.load(Ordering::Relaxed)),
            output_peak_right: f32::from_bits(
                self.shared.output_peak_right.load(Ordering::Relaxed),
            ),
            channel_peaks: if self.shared.channel_meters_active.load(Ordering::Acquire) {
                self.shared
                    .track_meters
                    .0
                    .iter()
                    .chain(self.shared.bus_meters.0.iter())
                    .filter_map(AtomicMeterSlot::load)
                    .collect()
            } else {
                HashMap::new()
            },
            output_buffer_frames: self.shared.output_buffer_frames.load(Ordering::Relaxed),
            underruns: self.shared.underruns.load(Ordering::Relaxed),
            input_drops: self.shared.input_drops.load(Ordering::Relaxed),
            direct_monitor: dry,
            direct_monitor_underruns: self.shared.direct_monitor_underruns.load(Ordering::Relaxed),
            capture_diagnostics: self
                ._input
                .as_ref()
                .and_then(crate::windows_audio::stream_diagnostics),
            playback_diagnostics: crate::windows_audio::stream_diagnostics(&self._output),
            tuner_reading: self.tuner.reading(),
            chord_map_preview_index: self
                .shared
                .chord_map_preview_index
                .load(Ordering::Relaxed)
                .checked_sub(1)
                .map(|index| index as usize),
        }
    }
    /// Tuning is independent of transport, track arming, and monitoring.
    /// Source/calibration changes invalidate previous notes immediately.
    pub fn set_tuner(&self, settings: crate::tuner::TunerSettings) {
        self.tuner.configure(settings);
    }
    pub fn set_monitor_mono(&self, enabled: bool) {
        self.shared.monitor_mono.store(enabled, Ordering::Relaxed);
    }
    /// Audition a chord without replacing or editing the current arrangement.
    pub fn audition_chord_map(&self, notes: &[u8]) -> Result<(), String> {
        self.audition_chord_map_path(&[notes.to_vec()])
    }
    /// The native bus schedules a maximum of 16 chords on the output sample clock.
    pub fn audition_chord_map_path(&self, chords: &[Vec<u8>]) -> Result<(), String> {
        if self.shared.recording.load(Ordering::Relaxed)
            || f64::from_bits(self.shared.count_in_beats_remaining.load(Ordering::Relaxed)) > 0.0
        {
            return Err("Finish recording before auditioning chord inspiration".into());
        }
        let preview = chord_map_audition::ChordPreview::prepare(chords, self.settings.sample_rate)?;
        self.commands
            .send(Command::ChordMapPreview(preview))
            .map_err(|error| error.to_string())
    }
    /// Close only the temporary chord sound, leaving song playback untouched.
    pub fn stop_chord_map_audition(&self) {
        let _ = self.commands.send(Command::StopChordMapPreview);
    }
    pub fn control_panel_device(&self) -> cpal::Device {
        self.control_device.clone()
    }
    pub fn update_project(&self, project: &Project, directory: &Path) {
        let _route = self.shared.monitor_route_write.lock().unwrap();
        let revision = self.shared.monitor_revision.fetch_add(1, Ordering::SeqCst) + 1;
        if project.validate().is_ok() {
            let (effective, _) = crate::recording_mode::effective_project(
                project,
                self.shared
                    .auto_low_latency_recording
                    .load(Ordering::Relaxed),
            );
            let mut matrix = direct_monitoring::matrix(&effective, legacy_source(&self.shared));
            // Removing a dry route is immediate. A new dry route must wait for
            // old worker-monitored frames to leave the playback queue.
            let worker_mask = self.shared.worker_monitor_mask.load(Ordering::SeqCst) as u8;
            for row in &mut matrix {
                for (channel, gain) in row.iter_mut().enumerate() {
                    if worker_mask & (1 << channel) != 0 {
                        *gain = 0.0;
                    }
                }
            }
            self.shared.monitor_matrix.store(matrix);
            self.shared
                .monitor_route_revision
                .fetch_add(1, Ordering::SeqCst);
            self.shared.monitor_direct_active.store(
                matrix.iter().flatten().any(|gain| *gain != 0.0),
                Ordering::Relaxed,
            );
            *self.shared.monitor_project.lock().unwrap() = Some(project.clone());
        }
        let _ = self.commands.send(Command::Project(
            project.clone(),
            directory.to_path_buf(),
            revision,
        ));
    }
    pub fn set_auto_low_latency_recording(&mut self, enabled: bool) {
        self.settings.auto_low_latency_recording = enabled;
        self.shared
            .auto_low_latency_recording
            .store(enabled, Ordering::Relaxed);
        // The application follows this with the current project transaction.
    }
    /// Exercise the live input path while the render worker is deliberately
    /// stalled. This diagnostic never plays captured sound or writes a take.
    #[cfg(feature = "ui-screenshot")]
    pub fn validate_monitor_path(&self) -> Result<(), String> {
        // Publish silence before enabling any monitoring gain, preventing
        // headphone feedback even while project commands are still pending.
        self.shared.validation_silent.store(true, Ordering::SeqCst);
        let mut project = Project::new();
        project.master_gain = 1.0;
        let track_id = project.add_track(TrackKind::Audio);
        let track = project
            .find_track_mut(track_id)
            .expect("Validation track was just added");
        track.armed = true;
        track.monitor = true;
        track.audio_input = Some(legacy_source(&self.shared));
        track.gain = 1.0;
        track.pan = 0.0;
        self.update_project(&project, Path::new("."));
        self.commands
            .send(Command::StallForValidation(Duration::from_millis(300)))
            .map_err(|error| error.to_string())
    }
    pub fn play(&self) {
        let _ = self.commands.send(Command::Play);
    }
    /// Audition an isolated source without modifying the saved arrangement.
    /// The sample-clock worker owns the endpoint even when the UI is busy.
    pub fn preview(
        &self,
        request: Uuid,
        project: &Project,
        directory: &Path,
        start: f64,
        end: f64,
    ) -> Result<(), String> {
        project.validate()?;
        if !start.is_finite() || !end.is_finite() || start < 0.0 || end <= start {
            return Err("Preview needs a finite, positive source span".into());
        }
        if self.shared.recording.load(Ordering::Relaxed)
            || f64::from_bits(self.shared.count_in_beats_remaining.load(Ordering::Relaxed)) > 0.0
        {
            return Err("End the current take before auditioning an idea".into());
        }
        let _route = self.shared.monitor_route_write.lock().unwrap();
        self.shared.monitor_matrix.store([[0.0; 2]; 2]);
        self.shared
            .monitor_route_revision
            .fetch_add(1, Ordering::SeqCst);
        self.shared.monitor_revision.fetch_add(1, Ordering::SeqCst);
        self.shared
            .monitor_direct_active
            .store(false, Ordering::Relaxed);
        *self.shared.monitor_project.lock().unwrap() = Some(project.clone());
        self.commands
            .send(Command::Preview {
                request,
                project: project.clone(),
                directory: directory.to_path_buf(),
                start,
                end,
            })
            .map_err(|error| error.to_string())
    }

    pub fn preview_samples(
        &self,
        request: Uuid,
        audio: crate::reference_audition::SampleAudition,
    ) -> Result<(), String> {
        if self.shared.recording.load(Ordering::Relaxed)
            || f64::from_bits(self.shared.count_in_beats_remaining.load(Ordering::Relaxed)) > 0.0
            || audio.sample_rate != self.settings.sample_rate
        {
            return Err("Finish recording and check the audio rate before previewing".into());
        }
        let _route = self.shared.monitor_route_write.lock().unwrap();
        self.shared.monitor_matrix.store([[0.0; 2]; 2]);
        self.shared.monitor_route_revision.fetch_add(1, Ordering::SeqCst);
        self.shared.monitor_direct_active.store(false, Ordering::Relaxed);
        self.commands
            .send(Command::SamplePreview { request, audio })
            .map_err(|error| error.to_string())
    }

    pub fn select_reference_side(&self, request: Uuid, side: crate::reference_audition::ReferenceSide) {
        let _ = self.commands.send(Command::ReferenceSide(request, side));
    }
    /// Start a sample-clock preroll with mandatory clicks without moving the timeline.
    pub fn start_count_in(&self, request: Uuid, beats: f64) -> Result<(), String> {
        if !beats.is_finite() || beats <= 0.0 || beats > 64.0 {
            return Err("Count-in must contain between zero and 64 beats".into());
        }
        self.commands
            .send(Command::CountIn(request, beats))
            .map_err(|error| error.to_string())
    }
    /// Prepare the WAV writer now; capture begins at the audible count-in boundary
    /// in the worker, even if the UI is busy or has not consumed its event yet.
    pub fn start_recording_count_in(
        &self,
        request: Uuid,
        beats: f64,
        track: Uuid,
        path: &Path,
        start: f64,
    ) -> Result<(), String> {
        self.start_recording_count_in_many(
            request,
            beats,
            vec![AudioRecordTarget {
                track_id: track,
                path: path.to_owned(),
                input_source: self.recording_source(track),
            }],
            start,
        )
    }
    fn recording_source(&self, track: Uuid) -> AudioInputSource {
        self.shared
            .monitor_project
            .lock()
            .unwrap()
            .as_ref()
            .and_then(|project| project.find_track(track))
            .and_then(|track| track.audio_input)
            .unwrap_or(legacy_source(&self.shared))
    }
    pub fn start_recording_count_in_many(
        &self,
        request: Uuid,
        beats: f64,
        targets: Vec<AudioRecordTarget>,
        start: f64,
    ) -> Result<(), String> {
        if self._input.is_none() {
            return Err("Select a working input device before recording".into());
        }
        if !beats.is_finite() || beats <= 0.0 || beats > 64.0 {
            return Err("Count-in must contain more than zero and at most 64 beats".into());
        }
        validate_recording_targets(
            &targets,
            start,
            self.shared.input_channels.load(Ordering::Relaxed),
        )?;
        self.commands
            .send(Command::CountInRecordMany {
                request,
                beats,
                targets,
                start,
            })
            .map_err(|error| error.to_string())
    }
    pub fn stop(&self) {
        let _ = self.commands.send(Command::Stop);
    }
    pub fn pause(&self) {
        let beat = f64::from_bits(self.shared.position.load(Ordering::Relaxed));
        let _ = self.commands.send(Command::Pause(beat));
    }
    pub fn set_input_processing(&self, settings: InputProcessingSettings) {
        self.shared
            .legacy_input_channel
            .store(settings.channel as u32, Ordering::Relaxed);
        self.shared
            .direct_input_settings
            .store(physical_processing(settings));
        let monitor_project = self.shared.monitor_project.lock().unwrap().clone();
        if let Some(project) = monitor_project.as_ref() {
            let (effective, _) = crate::recording_mode::effective_project(
                project,
                self.shared
                    .auto_low_latency_recording
                    .load(Ordering::Relaxed),
            );
            let mut matrix =
                direct_monitoring::matrix(&effective, source_from_channel(settings.channel));
            let worker_mask = self.shared.worker_monitor_mask.load(Ordering::SeqCst) as u8;
            for row in &mut matrix {
                for (channel, gain) in row.iter_mut().enumerate() {
                    if worker_mask & (1 << channel) != 0 {
                        *gain = 0.0;
                    }
                }
            }
            write_monitor_matrix(&self.shared, matrix);
        }
        let _ = self
            .commands
            .send(Command::InputProcessing(settings.sanitized()));
    }
    pub fn seek(&self, beat: f64) {
        let beat = if beat.is_finite() { beat.max(0.0) } else { 0.0 };
        self.shared
            .position
            .store(beat.to_bits(), Ordering::Relaxed);
        let _ = self.commands.send(Command::Seek(beat));
    }
    pub fn panic(&self) {
        let _ = self.commands.send(Command::Panic);
    }
    pub fn audition_note(&self, track: Uuid, note: u8, velocity: f32) {
        let _ = self.commands.send(Command::AuditionNote(track, note, velocity));
    }
    pub fn note(&self, track: Uuid, note: u8, velocity: f32, on: bool) {
        let _ = self.commands.send(Command::Note(track, note, velocity, on));
    }
    pub fn controller(&self, track: Uuid, controller: u8, value: u8) {
        let _ = self
            .commands
            .send(Command::Controller(track, controller, value));
    }
    pub fn pitch_bend(&self, track: Uuid, value: u16) {
        let _ = self.commands.send(Command::Bend(track, value));
    }
    pub fn metronome(&self, on: bool) {
        let _ = self.commands.send(Command::Metronome(on));
    }
    pub fn open_editor(&self, track: Uuid) {
        let _ = self.commands.send(Command::OpenEditor(track));
    }
    pub fn close_editor(&self, track: Uuid) {
        let _ = self.commands.send(Command::CloseEditor(track));
    }
    pub fn retry_failed_instrument(&self, track: Uuid) {
        let _ = self.commands.send(Command::RetryFailedInstrument(track));
    }
    pub fn set_parameter(&self, track: Uuid, id: u32, value: f64) {
        let _ = self.commands.send(Command::Parameter(track, id, value));
    }
    pub fn request_parameters(&self, track: Uuid) {
        let _ = self.commands.send(Command::GetParameters(track));
    }
    pub fn request_states(&self) {
        let _ = self.commands.send(Command::GetState);
    }
    pub fn request_track_effect_states(&self, track: Uuid) {
        let _ = self.commands.send(Command::GetEffectState(track));
    }
    pub fn request_instrument_state(&self, track: Uuid) {
        let _ = self.commands.send(Command::GetInstrumentState(track));
    }
    pub fn start_recording(&self, track: Uuid, path: &Path, beat: f64) -> Result<(), String> {
        self.start_recording_many(
            vec![AudioRecordTarget {
                track_id: track,
                path: path.to_owned(),
                input_source: self.recording_source(track),
            }],
            beat,
        )
    }
    pub fn start_recording_many(
        &self,
        targets: Vec<AudioRecordTarget>,
        start: f64,
    ) -> Result<(), String> {
        if self._input.is_none() {
            return Err("Select a working input device before recording".into());
        }
        if self.shared.recording.load(Ordering::Relaxed) {
            return Err("Already recording".into());
        }
        validate_recording_targets(
            &targets,
            start,
            self.shared.input_channels.load(Ordering::Relaxed),
        )?;
        self.commands
            .send(Command::RecordMany(targets, start))
            .map_err(|error| error.to_string())
    }
    pub fn stop_recording(&self) {
        let cutoff = std::time::Instant::now();
        if let Some(id) = request_recording_stop(&self.shared, cutoff) {
            let shared = Arc::downgrade(&self.shared);
            // The normal worker drains capture first. A stalled DLL must still
            // allow the independent WAV writer to finalize within a bound.
            thread::spawn(move || {
                thread::sleep(Duration::from_secs(2));
                if let Some(shared) = shared.upgrade() {
                    disconnect_stopped_recording(&shared, id);
                }
            });
        }
        let _ = self.commands.send(Command::StopRecord(cutoff));
    }
    /// Suppress existing arrangement on MIDI capture tracks while keeping
    /// controller/UI notes live. Must be queued before starting the transport.
    pub fn set_midi_recording_tracks(&self, tracks: &[Uuid]) {
        let _ = self.commands.send(Command::MidiRecordingTracks(
            tracks.iter().copied().collect(),
        ));
    }
    /// Waits for prior commands and WAV finalization before replacing the project/device.
    pub fn flush(&self) -> Result<(), String> {
        let (tx, rx) = bounded(1);
        self.commands
            .send(Command::Barrier(tx))
            .map_err(|e| e.to_string())?;
        rx.recv_timeout(Duration::from_secs(5)).map_err(|_| {
            "Audio worker is busy; keep the session open until recording finalizes".into()
        })
    }
    /// An asynchronous barrier keeps close handling responsive while recording finalizes.
    pub fn start_loopback_test(&self, request: Uuid) -> Result<(), String> {
        if self._input.is_none() || self.shared.input_channels.load(Ordering::Relaxed) == 0 {
            return Err("No active audio input device; connect or enable a loopback input first.".into());
        }
        self.commands
            .send(Command::StartLoopbackTest(request))
            .map_err(|error| error.to_string())
    }
    pub fn cancel_loopback_test(&self, request: Uuid) {
        let _ = self.commands.send(Command::CancelLoopbackTest(request));
    }
    pub fn barrier(&self) -> Receiver<()> {
        let (tx, rx) = bounded(1);
        let _ = self.commands.send(Command::Barrier(tx));
        rx
    }
}
fn finish_worker(worker: JoinHandle<()>, timeout: Duration) -> bool {
    let deadline = std::time::Instant::now() + timeout;
    while !worker.is_finished() && std::time::Instant::now() < deadline {
        thread::sleep(Duration::from_millis(5));
    }
    if worker.is_finished() {
        let _ = worker.join();
        true
    } else {
        // A faulty third-party DLL must not hold the application window open forever.
        // The worker retains ownership of its plugin; no cross-thread destruction occurs.
        drop(worker);
        false
    }
}
impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self._output.pause();
        if let Some(input) = &self._input {
            let _ = input.pause();
        }
        self.tuner.shutdown();
        // Input is paused, so the remaining ring contains only already
        // delivered callbacks. Keep the writer connected for the worker's
        // final drain; the owner-checked fallback still handles a stuck DLL.
        self.stop_recording();
        let _ = self.commands.send(Command::Shutdown);
        self.shared.running.store(false, Ordering::Relaxed);
        if let Some(worker) = self.shared.render_thread.get() {
            worker.unpark();
        }
        if let Some(worker) = self.thread.take() {
            let _ = finish_worker(worker, Duration::from_secs(2));
        }
    }
}

struct AudioAsset {
    start: f64,
    end: f64,
    offset_seconds: f64,
    edit: crate::clip_audio::AudioClipEdit,
    wave: Arc<WaveData>,
}
#[derive(Clone, PartialEq)]
struct MidiEvent {
    beat: f64,
    note: u8,
    velocity: f32,
    on: bool,
    voice_id: i32,
    release_beat: f64,
    /// A shared drum instrument schedules several editable MIDI lanes. Keep
    /// their identity so recording one lane suppresses only that lane.
    sequence_track: Uuid,
}
/// Both built-in instruments share MIDI scheduling, freezing and rendering.
/// The enum keeps source changes explicit without adding a virtual dispatch to
/// every generated sample.
enum NativeProcessor {
    Synth(Box<NativeSynth>),
    Drums(Box<DrumSynth>),
}
impl NativeProcessor {
    fn new(instrument: &NativeInstrument, rate: u32) -> Self {
        match instrument {
            NativeInstrument::Synth(settings) => {
                Self::Synth(Box::new(NativeSynth::new(settings, rate)))
            }
            NativeInstrument::Drums(settings) => {
                Self::Drums(Box::new(DrumSynth::new(settings, rate)))
            }
        }
    }
    fn update(&mut self, instrument: &NativeInstrument) {
        match (self, instrument) {
            (Self::Synth(synth), NativeInstrument::Synth(settings)) => synth.update(settings),
            (Self::Drums(drums), NativeInstrument::Drums(settings)) => drums.update(settings),
            _ => unreachable!("A native source change constructs a new renderer"),
        }
    }
    fn process(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        events: &[(PluginNoteEvent, i32)],
        controls: &[(usize, MidiControl)],
    ) {
        match self {
            Self::Synth(synth) => synth.process_with_controls(left, right, events, controls),
            Self::Drums(drums) => drums.process(left, right, events),
        }
    }
    fn panic(&mut self) {
        match self {
            Self::Synth(synth) => synth.panic(),
            Self::Drums(drums) => drums.panic(),
        }
    }
    fn release_voices(&mut self, voices: &HashSet<i32>) {
        match self {
            Self::Synth(synth) => synth.release_voices(voices),
            Self::Drums(drums) => drums.release_voices(voices),
        }
    }
    fn control_change(&mut self, controller: u8, value: u8) {
        match self {
            Self::Synth(synth) => synth.control_change(controller, value),
            Self::Drums(drums) => drums.control_change(controller, value),
        }
    }
    fn pitch_bend(&mut self, value: u16) {
        match self {
            Self::Synth(synth) => synth.pitch_bend(value),
            Self::Drums(drums) => drums.pitch_bend(value),
        }
    }
    #[cfg(test)]
    fn active_voice_count(&self) -> usize {
        match self {
            Self::Synth(synth) => synth.active_voice_count(),
            Self::Drums(drums) => drums.active_voice_count(),
        }
    }
}
#[derive(Clone)]
enum CachedWave {
    Stereo(Arc<WaveData>),
    Instrument(Arc<frozen_instrument::CachedOutputs>),
}

struct FrozenInstrument {
    path: PathBuf,
    signature: String,
    end: f64,
    wave: Arc<frozen_instrument::CachedOutputs>,
}

struct RenderTrack {
    spectrum: Option<std::sync::Arc<crate::spectrum::Tap>>,
    track: Track,
    plugin: Option<PluginInstrument>,
    instrument_startup: Option<instrument_startup::PendingInstrument>,
    instrument_failure: Option<instrument_startup::StartupRequest>,
    synth: Option<NativeProcessor>,
    audio: Vec<AudioAsset>,
    frozen_instrument: Option<FrozenInstrument>,
    events: Vec<MidiEvent>,
    controls: Vec<MidiControlPoint>,
    pending_controls: Vec<(usize, MidiControl)>,
    sequenced_controls: [MidiControl; MidiControl::COUNT],
    chase_controls: bool,
    pending: Vec<(PluginNoteEvent, i32)>,
    audition_releases: std::collections::HashMap<i32, (u8, usize)>,
    delay: std::collections::VecDeque<[f32; 2]>,
    needs_chase: bool,
    chase_voices: Option<std::collections::HashSet<i32>>,
    frozen: bool,
    base_state: Vec<u8>,
    effects: AudioRack,
    /// One persistent audio graph for the shared instrument's physical outputs.
    /// Editable MIDI lanes never allocate another instrument or effect graph.
    drum_audio: Option<DrumAudioMixer>,
    suppressed_drum_lane: bool,
    source_peak: f32,
    meter_peak: [f32; 2],
    source_note_seen: bool,
}

impl RenderTrack {
    fn frozen_end(&self) -> f64 {
        self.audio.iter().map(|asset| asset.end)
            .chain(self.frozen_instrument.iter().map(|cache| cache.end))
            .fold(0.0, f64::max)
    }
}

struct DrumAudioBus {
    lane: Uuid,
    bus: usize,
    gain: f32,
    pan: f32,
    effects: AudioRack,
    process_effects: bool,
    delay: std::collections::VecDeque<[f32; 2]>,
    meter_peak: [f32; 2],
}

/// Storage is prepared during project updates. Each native output is read once,
/// processed once, and added once before the parent rack and fader.
struct DrumAudioMixer {
    routes: Vec<DrumAudioBus>,
    left: Box<[f32; BLOCK]>,
    right: Box<[f32; BLOCK]>,
    frames: Box<[[f32; 2]; BLOCK]>,
    dry: Box<[[f32; 2]; BLOCK]>,
    dry_delay: std::collections::VecDeque<[f32; 2]>,
    latency: usize,
    rate: u32,
    transport: (f64, i64, f64, bool),
}

impl DrumAudioMixer {
    fn new() -> Self {
        Self {
            routes: Vec::new(),
            left: Box::new([0.0; BLOCK]),
            right: Box::new([0.0; BLOCK]),
            frames: Box::new([[0.0; 2]; BLOCK]),
            dry: Box::new([[0.0; 2]; BLOCK]),
            dry_delay: Default::default(),
            latency: 0,
            rate: 48_000,
            transport: (120.0, 0, 0.0, false),
        }
    }

    #[cfg(test)]
    fn update(
        &mut self,
        project: &Project,
        effective: &Project,
        source: Uuid,
        rate: u32,
        directory: &Path,
        live: bool,
    ) -> Result<(), String> {
        self.update_transferred(project,effective,source,rate,directory,live,&mut effect_graph::EffectTransfers::default())
    }

    #[allow(clippy::too_many_arguments)]
    fn update_transferred(
        &mut self, project: &Project, effective: &Project, source: Uuid, rate: u32,
        directory: &Path, live: bool, transfers: &mut effect_graph::EffectTransfers,
    ) -> Result<(), String> {
        self.rate = rate.max(1);
        let mut previous = std::mem::take(&mut self.routes);
        for route in crate::external_drum_rack::audio_routes(project, source) {
            let Some(lane) = effective.find_track(route.lane) else {
                continue;
            };
            let mut bus = previous
                .iter()
                .position(|old| old.lane == route.lane && old.bus == route.bus)
                .map(|index| previous.remove(index))
                .unwrap_or_else(|| DrumAudioBus {
                    lane: route.lane,
                    bus: route.bus,
                    gain: lane.gain,
                    pan: lane.pan,
                    effects: AudioRack::new(rate),
                    process_effects: false,
                    delay: Default::default(),
                    meter_peak: [0.0; 2],
                });
            bus.gain = lane.gain;
            bus.pan = lane.pan;
            transfers.adopt(MixerNode::Track(route.lane), &mut bus.effects)?;
            bus.effects
                .update(&lane.effects, directory, live, project.time_signature)?;
            bus.process_effects = lane.effects.iter().any(|effect| effect.enabled);
            self.routes.push(bus);
        }
        self.refresh_latency();
        Ok(())
    }

    fn refresh_latency(&mut self) {
        self.latency = self
            .routes
            .iter()
            .map(|route| route.effects.latency_frames())
            .max()
            .unwrap_or(0);
        for route in &mut self.routes {
            let compensation = self.latency.saturating_sub(route.effects.latency_frames());
            if route.delay.len() != compensation {
                route.delay = std::iter::repeat_n([0.0; 2], compensation).collect();
            }
        }
        if self.dry_delay.len() != self.latency {
            self.dry_delay = std::iter::repeat_n([0.0; 2], self.latency).collect();
        }
    }

    fn tail_seconds(&self) -> f64 {
        self.routes
            .iter()
            .map(|route| route.effects.tail_seconds())
            .fold(0.0, f64::max)
    }

    fn reset(&mut self) {
        for route in &mut self.routes {
            route.effects.reset();
            route.delay.iter_mut().for_each(|frame| *frame = [0.0; 2]);
            route.meter_peak = [0.0; 2];
        }
        self.dry_delay
            .iter_mut()
            .for_each(|frame| *frame = [0.0; 2]);
    }

    fn mix_outputs(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        buses: usize,
        mut read: impl FnMut(usize, &mut [f32], &mut [f32]) -> Result<(), String>,
    ) -> Result<f32, String> {
        let count = left.len();
        if count == 0 || count > BLOCK || right.len() != count {
            return Err("Shared drum buffers must have equal, nonzero block lengths".into());
        }
        left.fill(0.0);
        right.fill(0.0);
        let mut peak = 0.0_f32;
        for route in &mut self.routes {
            if route.bus >= buses {
                route.meter_peak = smooth_meter_peak(route.meter_peak, [0.0; 2], count, self.rate);
            }
        }
        // Accumulate unmapped outputs separately so their common alignment
        // queue advances once per sample rather than once per output bus.
        self.dry[..count].fill([0.0; 2]);
        for index in 0..buses {
            read(index, &mut self.left[..count], &mut self.right[..count])?;
            for i in 0..count {
                let l = if self.left[i].is_finite() {
                    self.left[i]
                } else {
                    0.0
                };
                let r = if self.right[i].is_finite() {
                    self.right[i]
                } else {
                    0.0
                };
                peak = peak.max(l.abs()).max(r.abs());
                self.frames[i] = [l, r];
            }
            if let Some(route) = self.routes.iter_mut().find(|route| route.bus == index) {
                if route.process_effects {
                    let (bpm, sample, beat, playing) = self.transport;
                    route.effects.process(
                        &mut self.frames[..count],
                        |_, _| false,
                        bpm,
                        sample,
                        beat,
                        playing,
                    )?;
                }
                let pan = route.pan.clamp(-1.0, 1.0);
                let l = route.gain * (1.0 - pan.max(0.0));
                let r = route.gain * (1.0 + pan.min(0.0));
                let mut bus_peak = [0.0_f32; 2];
                for i in 0..count {
                    let frame = self.frames[i];
                    let frame = if route.delay.is_empty() {
                        frame
                    } else {
                        let delayed = route.delay.pop_front().unwrap_or([0.0; 2]);
                        route.delay.push_back(frame);
                        delayed
                    };
                    let sl = frame[0] * l;
                    let sr = frame[1] * r;
                    bus_peak[0] = bus_peak[0].max(sl.abs());
                    bus_peak[1] = bus_peak[1].max(sr.abs());
                    left[i] += sl;
                    right[i] += sr;
                }
                route.meter_peak = smooth_meter_peak(route.meter_peak, bus_peak, count, self.rate);
            } else {
                for (mixed, frame) in self.dry[..count].iter_mut().zip(&self.frames[..count]) {
                    mixed[0] += frame[0];
                    mixed[1] += frame[1];
                }
            }
        }
        for i in 0..count {
            let frame = if self.dry_delay.is_empty() {
                self.dry[i]
            } else {
                let delayed = self.dry_delay.pop_front().unwrap_or([0.0; 2]);
                self.dry_delay.push_back(self.dry[i]);
                delayed
            };
            left[i] += frame[0];
            right[i] += frame[1];
        }
        Ok(peak)
    }
}
impl RenderTrack {
    fn release_voices(&mut self, voices: &HashSet<i32>) {
        if let Some(plugin) = &mut self.plugin {
            let _ = plugin.release_voices(voices);
        }
        if let Some(synth) = &mut self.synth {
            synth.release_voices(voices);
        }
    }
    fn panic_source(&mut self) {
        if let Some(plugin) = &mut self.plugin {
            let _ = plugin.panic();
        }
        if let Some(synth) = &mut self.synth {
            synth.panic();
        }
        self.reset_sequenced_controls();
    }
    fn reset_sequenced_controls(&mut self) {
        let previous = std::mem::replace(&mut self.sequenced_controls, MidiControl::NEUTRAL);
        for (value, neutral) in previous.into_iter().zip(MidiControl::NEUTRAL) {
            if value != neutral {
                match neutral {
                    MidiControl::PitchBend(value) => self.pitch_bend(value),
                    MidiControl::Modulation(value) => self.control_change(1, value),
                    MidiControl::Sustain(value) => self.control_change(64, value),
                }
            }
        }
    }
    fn schedule_controls(&mut self, start: f64, end: f64, frames: usize, rate: u32, tempo: &TempoTimeline, chase: bool) {
        self.pending_controls.clear();
        let first = self.controls.partition_point(|point| point.beat < start);
        if chase || self.chase_controls {
            let mut initial = MidiControl::NEUTRAL;
            let mut seen = [false; MidiControl::COUNT];
            for point in self.controls[..first].iter().rev() {
                let index = point.control.index();
                if !seen[index] {
                    seen[index] = true;
                    initial[index] = point.control;
                }
                if seen.iter().all(|seen| *seen) {
                    break;
                }
            }
            for (index, (last, value)) in self.sequenced_controls.iter_mut().zip(initial).enumerate() {
                if *last != value || self.controls.iter().any(|point| point.control.index() == index) {
                    self.pending_controls.push((0, value));
                    *last = value;
                }
            }
            self.chase_controls = false;
        }
        for point in self.controls[first..].iter().take_while(|point| point.beat < end) {
            let offset = (tempo.seconds_between(start, point.beat) * f64::from(rate))
                .round().clamp(0.0, (frames - 1) as f64) as usize;
            self.pending_controls.push((offset, point.control));
            self.sequenced_controls[point.control.index()] = point.control;
        }
    }
    fn control_change(&mut self, controller: u8, value: u8) {
        if let Some(plugin) = &mut self.plugin {
            let _ = plugin.control_change(controller, value);
        }
        if let Some(synth) = &mut self.synth {
            synth.control_change(controller, value);
        }
    }
    fn pitch_bend(&mut self, value: u16) {
        if let Some(plugin) = &mut self.plugin {
            let _ = plugin.pitch_bend(value);
        }
        if let Some(synth) = &mut self.synth {
            synth.pitch_bend(value);
        }
    }
}
pub struct Renderer {
    project: Project,
    project_directory: PathBuf,
    effective_project: Project,
    auto_low_latency_recording: bool,
    recording_mode_allowed: bool,
    recording_mode: crate::recording_mode::RecordingModePlan,
    tempo: TempoTimeline,
    tracks: Vec<RenderTrack>,
    rate: u32,
    position: f64,
    playing: bool,
    loop_wrapped: bool,
    metronome: bool,
    click_left: u32,
    count_in: Option<CountIn>,
    count_in_complete: Option<CountInBoundary>,
    max_latency: usize,
    chase: bool,
    assets: HashMap<PathBuf, Arc<WaveData>>,
    limit_output: bool,
    midi_recording_tracks: HashSet<Uuid>,
    master_effects: AudioRack,
    bus_effects: Vec<(Uuid, AudioRack)>,
    bus_meter_peaks: Vec<(Uuid, [f32; 2])>,
    routing: Option<routed_audio::RoutingRuntime>,
    routing_source_latency: Vec<usize>,
    routing_rack_latency: Vec<usize>,
    /// The device callback already mixes dry tracks; only wet input goes here.
    direct_monitoring: bool,
    /// Only the device worker opts into armed/monitored instrument audition.
    /// Offline renderers retain valid source caches irrespective of track arm.
    live_inputs_active: bool,
    preview: Option<(Uuid, f64)>,
    preview_drain: Option<(Uuid, usize)>,
    preview_complete: Option<Uuid>,
    preview_finished_hold: bool,
    /// Offline analysis alone opts into capture. Playback allocates no stem
    /// buffers and performs no capture work beyond checking this option.
    mix_capture: Option<Box<MixCapture>>,
    instrument_events: Vec<EngineEvent>,
    #[cfg(test)]
    instrument_loader: Option<instrument_startup::InstrumentLoader>,
}

struct MixCapture {
    tracks: Vec<Option<MixCaptureTrack>>,
    offset: usize,
    nonfinite_master: bool,
}
struct MixCaptureTrack {
    id: Uuid,
    frames: [[f32; 2]; BLOCK],
    /// Align pre-master contributions with the master's declared latency.
    master_delay: std::collections::VecDeque<[f32; 2]>,
}

struct CountIn {
    request: Uuid,
    start_beat: f64,
    beats: f64,
    frames_per_beat: f64,
    frames_per_click: f64,
    total_frames: u64,
    rendered_frames: u64,
}
struct CountInBoundary {
    request: Uuid,
    start_beat: f64,
    /// Frame offset within the latest render call where arrangement starts.
    offset: usize,
}
fn graph_latency(tracks: impl Iterator<Item = (bool, usize)>, audition: bool) -> usize {
    tracks
        .filter(|(muted, _)| !audition || !muted)
        .map(|(_, latency)| latency)
        .max()
        .unwrap_or(0)
}

/// Shared drum racks keep one instrument on the parent. Their children are
/// editable MIDI lanes. Configured output owners retain FX metadata for the
/// parent audio graph, without becoming independent instruments or outputs.
/// Legacy racks retain their original per-pad playback until migrated.
pub(crate) fn external_drum_runtime_project(project: &Project) -> Project {
    let mut runtime = project.clone();
    for source in &project.tracks {
        let Some(rack) = &source.external_drum_rack else {
            continue;
        };
        let enabled = rack.enabled && crate::external_drum_rack::is_mt_track(source);
        if rack.shared_instance {
            let audio_routes = crate::external_drum_rack::audio_routes(project, source.id);
            let pads: Vec<_> = rack
                .bindings
                .iter()
                .filter_map(|binding| {
                    crate::external_drum_rack::owned_pad(project, source.id, binding)
                        .map(|pad| (binding, pad))
                })
                .collect();
            let any_pad_solo = pads.iter().any(|(_, pad)| pad.solo);
            let mut clips = Vec::new();
            let mut live_pad = false;
            let mut armed_pad = false;
            for (binding, pad) in pads {
                if enabled {
                    live_pad |= pad.armed || pad.monitor;
                    armed_pad |= pad.armed;
                }
                if enabled && !pad.muted && (!any_pad_solo || pad.solo) {
                    for clip in &pad.clips {
                        let ClipContent::Midi { notes } = &clip.content else {
                            continue;
                        };
                        let mut clip = clip.clone();
                        clip.content = ClipContent::Midi {
                            notes: notes
                                .iter()
                                .map(|note| {
                                    let mut note = note.clone();
                                    // A drum sub-lane is one voice. Preserve
                                    // every hit's timing/velocity, including
                                    // legacy off-key edits, without changing
                                    // the saved raw MIDI used for recovery.
                                    note.pitch = binding.output_note;
                                    note
                                })
                                .collect(),
                        };
                        clips.push(clip);
                    }
                }
                let child = runtime
                    .find_track_mut(pad.id)
                    .expect("Owned rack pad exists");
                child.plugin = None;
                child.native_instrument = None;
                child.render_cache = None;
                if !enabled || !audio_routes.iter().any(|route| route.lane == pad.id) {
                    child.effects.clear();
                }
                child.clips.clear();
                child.muted = true;
                child.solo = false;
                child.armed = false;
                child.monitor = false;
            }
            if enabled {
                let parent = runtime
                    .find_track_mut(source.id)
                    .expect("Rack source exists");
                parent.clips = clips;
                parent.solo |= any_pad_solo;
                parent.armed |= armed_pad;
                parent.monitor |= live_pad;
                if let Some(plugin) = &mut parent.plugin {
                    if !audio_routes.is_empty() {
                        // Once a lane claims a dedicated output, this graph
                        // manages every MT strip. A custom preset's old aux
                        // assignment must not leak an unrelated voice into it.
                        for channel in 0..crate::external_drum_rack::MT_MIXER_CHANNELS.len() {
                            plugin.parameters.insert(
                                40 + channel as u32,
                                crate::external_drum_rack::mt_output_normalized(0),
                            );
                        }
                    }
                    for route in &audio_routes {
                        // MT's output selector uses integer output numbers in
                        // a 128-step normalized parameter. Stay inside its
                        // quantization bin instead of rounding to a neighbor.
                        plugin.parameters.insert(
                            40 + u32::from(route.mixer_channel),
                            crate::external_drum_rack::mt_output_normalized(route.bus),
                        );
                    }
                }
            }
            continue;
        }
        for binding in &rack.bindings {
            let Some(pad) = crate::external_drum_rack::owned_pad(project, source.id, binding)
            else {
                continue;
            };
            let child = runtime
                .find_track_mut(pad.id)
                .expect("Owned rack pad exists");
            if !enabled {
                child.muted = true;
                child.solo = false;
                continue;
            }
            child.muted |= source.muted;
            child.solo |= source.solo;
            child.monitor |= source.armed || source.monitor;
            // Compose two stereo balance controls exactly, including opposite
            // pans, rather than applying a second fader to a frozen source.
            let left = (1.0 - source.pan.max(0.0)) * (1.0 - child.pan.max(0.0));
            let right = (1.0 + source.pan.min(0.0)) * (1.0 + child.pan.min(0.0));
            let scale = left.max(right);
            child.gain *= source.gain * scale;
            child.pan = if scale == 0.0 {
                0.0
            } else if left > right {
                right / left - 1.0
            } else {
                1.0 - left / right
            };
        }
        if enabled {
            let parent = runtime
                .find_track_mut(source.id)
                .expect("Rack source exists");
            parent.plugin = None;
            parent.native_instrument = None;
            parent.render_cache = None;
            parent.effects.clear();
            parent.muted = true;
            parent.solo = false;
        }
    }
    runtime
}
impl Renderer {
    /// Offline work owns a fresh graph, so changing its sampler process mode
    /// never reaches live playback. BBC's asynchronous real-time content load
    /// can otherwise finish after a fast render has already discarded its MIDI.
    /// The supported VST3 Offline mode waits for content when processing needs
    /// it, without guessing a disk-dependent preparation delay.
    fn prepare_offline_sources(
        &mut self,
        check_cancel: impl Fn() -> Result<(), String>,
    ) -> Result<usize, String> {
        check_cancel()?;
        let audible = self.audible_source_nodes();
        let mut prepared = 0;
        for (index,track) in self.tracks.iter_mut().enumerate() {
            track.spectrum = None;
            track.effects.prepare_offline_render()
                .map_err(|error| format!("Track '{}': {error}", track.track.name))?;
            if let Some(mixer) = &mut track.drum_audio {
                for route in &mut mixer.routes {
                    route.effects.prepare_offline_render()?;
                }
                mixer.refresh_latency();
            }
            if !track.frozen
                && audible[index]
                && is_bbc_track(&track.track)
                && track
                    .events
                    .iter()
                    .any(|event| event.on && event.velocity > 0.0)
                && let Some(plugin) = &mut track.plugin
            {
                check_cancel()?;
                plugin.prepare_offline_render().map_err(|error| {
                    format!("{} offline preparation: {error}", track.track.name)
                })?;
                check_cancel()?;
                prepared += 1;
            }
        }
        for (id, rack) in &mut self.bus_effects {
            let name = self.effective_project.routing.find_bus(*id).map_or("Bus", |bus| bus.name.as_str());
            rack.prepare_offline_render().map_err(|error| format!("Bus '{name}': {error}"))?;
        }
        self.master_effects.prepare_offline_render().map_err(|error| format!("Master: {error}"))?;
        self.update_latency_compensation(false)?;
        check_cancel()?;
        Ok(prepared)
    }

    /// A fresh free MT instance can accept MIDI while its SKIP screen keeps
    /// audio silent. Check the instrument before FX/faders so an intentional
    /// zero track gain is still a valid render. Muted, untriggered and cached
    /// sources do not require a live plug-in to produce sound.
    fn validate_mt_output(&self) -> Result<(), String> {
        let audible = self.audible_source_nodes();
        for (index,track) in self.tracks.iter().enumerate() {
            if crate::external_drum_rack::is_mt_track(&track.track)
                && !track.frozen
                && audible[index]
                && track.source_note_seen
                && track.source_peak == 0.0
            {
                return Err(format!(
                    "MT-PowerDrumKit on '{}' received MIDI but produced no audio. A fresh free instance may require SKIP in its editor; check its mapping, mixer and Out 1 routing. Offline renders create fresh instances, so they also need a ready MT configuration. Existing destination and sources were preserved.",
                    track.track.name
                ));
            }
        }
        Ok(())
    }

    fn validate_offline_source_output(&self) -> Result<(), String> {
        self.validate_mt_output()?;
        let audible = self.audible_source_nodes();
        for (index,track) in self.tracks.iter().enumerate() {
            if is_bbc_track(&track.track)
                && !track.frozen
                && audible[index]
                && track.source_note_seen
                && track.source_peak == 0.0
            {
                return Err(format!(
                    "BBC Symphony Orchestra on '{}' received MIDI but produced no audio. Its selected instrument may still be loading or unavailable; check the preset and sample content before retrying. Existing destination and sources were preserved.",
                    track.track.name
                ));
            }
        }
        Ok(())
    }
    pub fn new(project: Project, directory: &Path, rate: u32) -> Result<Self, String> {
        let mut renderer = Self {
            project: Project::new(),
            project_directory: PathBuf::from("."),
            effective_project: Project::new(),
            auto_low_latency_recording: false,
            recording_mode_allowed: true,
            recording_mode: Default::default(),
            tempo: TempoTimeline::new(120.0, &[]).expect("Default tempo"),
            tracks: Vec::new(),
            rate,
            position: 0.0,
            playing: false,
            loop_wrapped: false,
            metronome: false,
            click_left: 0,
            count_in: None,
            count_in_complete: None,
            max_latency: 0,
            chase: false,
            assets: HashMap::new(),
            limit_output: true,
            midi_recording_tracks: HashSet::new(),
            master_effects: AudioRack::new(rate),
            bus_effects: Vec::new(),
            bus_meter_peaks: Vec::new(),
            routing: None,
            routing_source_latency: Vec::new(),
            routing_rack_latency: Vec::new(),
            direct_monitoring: false,
            live_inputs_active: false,
            preview: None,
            preview_drain: None,
            preview_complete: None,
            preview_finished_hold: false,
            mix_capture: None,
            instrument_events: Vec::new(),
            #[cfg(test)]
            instrument_loader: instrument_startup::test_loader(),
        };
        renderer.set_project(project, directory)?;
        Ok(renderer)
    }
    pub fn set_project(&mut self, project: Project, directory: &Path) -> Result<(), String> {
        project.validate()?;
        let runtime_project = external_drum_runtime_project(&project);
        let (effective_project, recording_mode) = crate::recording_mode::effective_project(
            &runtime_project,
            self.live_inputs_active
                && self.auto_low_latency_recording
                && self.recording_mode_allowed,
        );
        if project
            .tracks
            .iter()
            .any(|track| track.native_instrument.is_some())
            && !(8_000..=384_000).contains(&self.rate)
        {
            return Err("Built-in instruments require a sample rate between 8 and 384 kHz".into());
        }
        self.preview_finished_hold = false;
        self.preview_drain = None;
        // A DLL may change CWD while its editor or instrument is constructed.
        // All source paths in this transaction keep the caller's original root.
        let directory = if directory.is_absolute() {
            directory.to_path_buf()
        } else {
            std::env::current_dir()
                .map_err(|e| e.to_string())?
                .join(directory)
        };
        let same_project = self.project.id == project.id;
        if !same_project || self.project.loop_region != project.loop_region {
            self.loop_wrapped = false;
        }
        if !same_project {
            self.midi_recording_tracks.clear();
            self.cancel_count_in();
        }
        let mut effect_transfers = self.collect_effect_transfers(&project, &directory);
        let mut old: HashMap<_, _> = std::mem::take(&mut self.tracks)
            .into_iter()
            .map(|t| (t.track.id, t))
            .collect();
        let mut assets = std::mem::take(&mut self.assets);
        let mut used = std::collections::HashSet::new();
        let mut errors = Vec::new();
        for ((original_track, track), effective_track) in project
            .tracks
            .iter()
            .zip(&runtime_project.tracks)
            .zip(&effective_project.tracks)
        {
            let live = self.live_inputs_active
                && track.kind == TrackKind::Midi
                && (track.armed || track.monitor);
            let available_cache = track
                .render_cache
                .as_ref()
                .filter(|c| {
                    c.signature == project.render_signature(original_track)
                        && (!live || track.native_instrument.is_none())
                })
                .and_then(|cache| {
                    let path = if Path::new(&cache.path).is_absolute() {
                        PathBuf::from(&cache.path)
                    } else {
                        directory.join(&cache.path)
                    };
                    let ports = project.routing.instrument_outputs(track.id);
                    let wave = if ports.is_empty() {
                        assets.get(&path).cloned().or_else(|| load_wave(&path).ok().map(Arc::new))
                            .map(CachedWave::Stereo)
                    } else {
                        let retained = old.get(&track.id).and_then(|previous| previous.frozen_instrument.as_ref())
                            .filter(|previous| previous.path == path && previous.signature == cache.signature);
                        match retained.map(|previous| Ok(previous.wave.clone()))
                            .unwrap_or_else(|| frozen_instrument::CachedOutputs::read(&path, ports).map(Arc::new))
                        {
                            Ok(wave) => Some(CachedWave::Instrument(wave)),
                            Err(error) => {
                                self.instrument_events.push(EngineEvent::Message(format!(
                                    "Cannot use Freeze audio on '{}': {error}. Loading the live instrument.", track.name
                                )));
                                None
                            }
                        }
                    };
                    wave.map(|wave| (cache.clone(), path, wave))
                });
            let mut cached = available_cache.clone().filter(|_| !live);
            let mut frozen = cached.is_some();
            let region_caches = if cached.is_none()
                && !(live && track.native_instrument.is_none())
            {
                project
                    .valid_region_caches(original_track)
                    .into_iter()
                    .filter_map(|rc| {
                        let path = if Path::new(&rc.path).is_absolute() {
                            PathBuf::from(&rc.path)
                        } else {
                            directory.join(&rc.path)
                        };
                        let wave = assets
                            .get(&path)
                            .cloned()
                            .or_else(|| load_wave(&path).ok().map(Arc::new));
                        wave.map(|wave| (rc.clone(), path, wave))
                    })
                    .collect::<Vec<_>>()
            } else {
                Vec::new()
            };
            let frozen_clip_ids: HashSet<Uuid> = region_caches
                .iter()
                .filter(|(rc, _, _)| rc.kind == crate::model::RegionCacheKind::Clip)
                .map(|(rc, _, _)| rc.region_id)
                .collect();
            let frozen_section_ranges: Vec<(f64, f64)> = region_caches
                .iter()
                .filter(|(rc, _, _)| rc.kind == crate::model::RegionCacheKind::Section)
                .map(|(rc, _, _)| (rc.start_beat, rc.end_beat))
                .collect();
            let has_unfrozen_midi = track.clips.iter().any(|clip| {
                if frozen_clip_ids.contains(&clip.id) {
                    return false;
                }
                clip.effective_notes().iter().any(|note| {
                    if note.velocity <= 0.0 || note.length_beats <= 0.0 {
                        return false;
                    }
                    let abs_start = clip.start_beat + note.start_beat;
                    !frozen_section_ranges
                        .iter()
                        .any(|&(s, e)| abs_start >= s - 1e-9 && abs_start < e - 1e-9)
                })
            });
            if !live && !frozen && !region_caches.is_empty() && !has_unfrozen_midi {
                frozen = true;
            }
            let mut previous = if same_project {
                old.remove(&track.id)
            } else {
                None
            };
            if self.live_inputs_active
                && available_cache.is_some()
                && previous.as_ref().is_some_and(|previous| {
                    previous.frozen
                        && track.plugin.as_ref().is_some_and(|reference| {
                            previous.instrument_startup.as_ref().is_some_and(|pending| {
                                pending.request.matches(
                                    project.id,
                                    track.id,
                                    reference,
                                    self.rate,
                                    project.time_signature,
                                )
                            }) || previous.instrument_failure.as_ref().is_some_and(|failed| {
                                failed.matches(
                                    project.id,
                                    track.id,
                                    reference,
                                    self.rate,
                                    project.time_signature,
                                )
                            })
                        })
                })
            {
                frozen = true;
            }
            let keep = previous.as_ref().is_some_and(|p| {
                p.frozen == frozen
                    && p.instrument_startup.as_ref().is_none_or(|pending| {
                        track.plugin.as_ref().is_some_and(|reference| {
                            pending.request.matches(
                                project.id,
                                track.id,
                                reference,
                                self.rate,
                                project.time_signature,
                            )
                        })
                    })
                    && p.instrument_failure.as_ref().is_none_or(|failed| {
                        track.plugin.as_ref().is_some_and(|reference| {
                            failed.matches(
                                project.id,
                                track.id,
                                reference,
                                self.rate,
                                project.time_signature,
                            )
                        })
                    })
                    && (frozen
                        || track.plugin.is_none()
                        || p.plugin.is_some()
                        || (self.live_inputs_active
                            && track.plugin.as_ref().is_some_and(|reference| {
                                p.instrument_startup.as_ref().is_some_and(|pending| {
                                    pending.request.matches(
                                        project.id,
                                        track.id,
                                        reference,
                                        self.rate,
                                        project.time_signature,
                                    )
                                }) || p.instrument_failure.as_ref().is_some_and(|failed| {
                                    failed.matches(
                                        project.id,
                                        track.id,
                                        reference,
                                        self.rate,
                                        project.time_signature,
                                    )
                                })
                            })))
                    && (frozen || track.native_instrument.is_none() || p.synth.is_some())
                    && p.track
                        .native_instrument
                        .as_ref()
                        .map(std::mem::discriminant)
                        == track.native_instrument.as_ref().map(std::mem::discriminant)
                    && p.track.plugin.as_ref().map(|p| (&p.path, &p.class_id))
                        == track.plugin.as_ref().map(|p| (&p.path, &p.class_id))
            });
            // A freeze/instrument transition replaces its source renderer, not
            // the user's delay/reverb state. Unrelated project edits also keep it.
            let retained_effects = if keep {
                None
            } else {
                previous
                    .as_mut()
                    .map(|rt| std::mem::replace(&mut rt.effects, AudioRack::new(self.rate)))
            };
            let retained_peak = if same_project {
                previous.as_ref().map_or([0.0; 2], |rt| rt.meter_peak)
            } else {
                [0.0; 2]
            };
            let mut rt = if keep {
                previous.unwrap()
            } else {
                RenderTrack {
                    spectrum: Some(crate::spectrum::tap(track.id,true)),
                    track: track.clone(),
                    plugin: None,
                    instrument_startup: None,
                    instrument_failure: None,
                    synth: None,
                    audio: Vec::new(),
                    frozen_instrument: None,
                    events: Vec::new(),
                    controls: Vec::new(),
                    pending_controls: Vec::new(),
                    sequenced_controls: MidiControl::NEUTRAL,
                    chase_controls: false,
                    pending: Vec::new(),
                    audition_releases: Default::default(),
                    delay: Default::default(),
                    needs_chase: true,
                    chase_voices: None,
                    frozen,
                    base_state: Vec::new(),
                    effects: retained_effects.unwrap_or_else(|| AudioRack::new(self.rate)),
                    drum_audio: None,
                    suppressed_drum_lane: false,
                    source_peak: 0.0,
                    meter_peak: retained_peak,
                    source_note_seen: false,
                }
            };
            rt.suppressed_drum_lane =
                crate::external_drum_rack::shared_lane_source(&project, original_track.id)
                    .is_some();
            // Configured lane racks belong only to the parent bus processor.
            // Keeping a second EffectChain here would double their DSP storage.
            if !rt.suppressed_drum_lane {
                effect_transfers.adopt(MixerNode::Track(original_track.id), &mut rt.effects)?;
            }
            rt.effects.update(
                if rt.suppressed_drum_lane {
                    &[]
                } else {
                    &effective_track.effects
                },
                &directory,
                self.live_inputs_active,
                project.time_signature,
            )?;
            let shared_audio = !frozen
                && crate::external_drum_rack::is_mt_track(track)
                && track
                    .external_drum_rack
                    .as_ref()
                    .is_some_and(|rack| rack.enabled && rack.shared_instance);
            if shared_audio {
                rt.drum_audio
                    .get_or_insert_with(DrumAudioMixer::new)
                    .update_transferred(
                        &project,
                        &effective_project,
                        track.id,
                        self.rate,
                        &directory,
                        self.live_inputs_active,
                        &mut effect_transfers,
                    )?;
            } else {
                rt.drum_audio = None;
            }
            if !frozen && let Some(instrument) = &track.native_instrument {
                if let Some(synth) = &mut rt.synth {
                    if rt.track.native_instrument != track.native_instrument {
                        synth.update(instrument);
                    }
                } else {
                    rt.synth = Some(NativeProcessor::new(instrument, self.rate));
                }
            }
            let previous_events = rt.events.clone();
            let old_parameters = rt
                .track
                .plugin
                .as_ref()
                .map(|p| p.parameters.clone())
                .unwrap_or_default();
            let mut state_reloaded = false;
            if keep
                && rt.track.plugin.as_ref().map(|p| &p.state)
                    != track.plugin.as_ref().map(|p| &p.state)
                && let Some(reference) = &track.plugin
                && let Some(plugin) = &mut rt.plugin
            {
                let _ = plugin.panic();
                let state = if reference.state.is_empty() {
                    &rt.base_state
                } else {
                    &reference.state
                };
                if let Err(e) = plugin.load_state(state) {
                    errors.push(e);
                }
                state_reloaded = true;
                rt.needs_chase = true;
                rt.chase_voices = None;
            }
            if !keep
                && !frozen
                && let Some(reference) = &track.plugin
            {
                if self.live_inputs_active {
                    let request = instrument_startup::StartupRequest {
                        project_id: project.id,
                        track_id: track.id,
                        epoch: Uuid::new_v4(),
                        reference: reference.clone(),
                        descriptor_path: if Path::new(&reference.path).is_absolute() {
                            PathBuf::from(&reference.path)
                        } else {
                            directory.join(&reference.path)
                        },
                        rate: self.rate,
                        time_signature: project.time_signature,
                    };
                    #[cfg(test)]
                    let loader = self.instrument_loader.clone();
                    #[cfg(not(test))]
                    let loader = None;
                    match instrument_startup::PendingInstrument::spawn(request.clone(), loader) {
                        Ok(pending) => {
                            rt.instrument_startup = Some(pending);
                            self.instrument_events.push(EngineEvent::Message(format!(
                                "Loading {} on '{}'…",
                                reference.name, track.name
                            )));
                        }
                        Err(error) => {
                            rt.instrument_failure = Some(request);
                            self.instrument_events.push(EngineEvent::InstrumentFailed {
                                track_id: track.id,
                                path: reference.path.clone(),
                                class_id: reference.class_id.clone(),
                                error,
                            });
                        }
                    }
                } else {
                    let descriptor = PluginDescriptor {
                        path: PathBuf::from(&reference.path),
                        class_id: reference.class_id.clone(),
                        name: reference.name.clone(),
                        vendor: String::new(),
                        category: "Instrument".into(),
                    };
                    match PluginInstrument::load(&descriptor, self.rate as f64, BLOCK) {
                        Ok(mut plugin) => {
                            // An empty project state always means the instrument's initial preset,
                            // including when undo crosses a later saved state snapshot.
                            rt.base_state = plugin.save_state().unwrap_or_default();
                            if !reference.state.is_empty()
                                && let Err(e) = plugin.load_state(&reference.state)
                            {
                                errors.push(format!("{} state: {e}", track.name));
                            }
                            rt.plugin = Some(plugin);
                        }
                        Err(e) => errors.push(format!("{}: {e}", track.name)),
                    }
                }
            }
            if let Some(reference) = &track.plugin
                && let Some(plugin) = &mut rt.plugin
                && (!keep || state_reloaded || old_parameters != reference.parameters)
            {
                if keep
                    && old_parameters
                        .keys()
                        .any(|key| !reference.parameters.contains_key(key))
                {
                    let state = if reference.state.is_empty() {
                        &rt.base_state
                    } else {
                        &reference.state
                    };
                    let _ = plugin.panic();
                    if let Err(e) = plugin.load_state(state) {
                        errors.push(e);
                    }
                    rt.needs_chase = true;
                    rt.chase_voices = None;
                }
                for (&id, &value) in &reference.parameters {
                    if let Err(e) = plugin.set_parameter(id, value) {
                        errors.push(e);
                    }
                }
            }
            // A missing VST cannot audition, but its saved arrangement cache
            // remains a usable backing source. The load error stays visible.
            if live
                && rt.plugin.is_none()
                && rt.synth.is_none()
                && let Some(cache) = available_cache
            {
                cached = Some(cache);
                frozen = true;
                rt.frozen = true;
                // The fallback is an already summed cache containing the child
                // mix. Its lane processors must not add latency or tails again.
                rt.drum_audio = None;
            }
            rt.track = track.clone();
            rt.source_peak = 0.0;
            rt.source_note_seen = false;
            rt.audio.clear();
            rt.frozen_instrument = None;
            rt.events.clear();
            let controls = if frozen { Vec::new() } else { midi_expression::schedule(&track.clips) };
            if !keep || controls != rt.controls {
                rt.chase_controls = true;
            }
            rt.controls = controls;
            let mut next_voice_id = 0;
            if let Some((cache, path, wave)) = cached {
                match wave {
                    CachedWave::Stereo(wave) => {
                        used.insert(path.clone());
                        assets.insert(path, wave.clone());
                        rt.audio.push(AudioAsset {
                            start: 0.0,
                            end: cache.length_beats,
                            offset_seconds: 0.0,
                            edit: Default::default(),
                            wave,
                        });
                    }
                    CachedWave::Instrument(wave) => {
                        rt.frozen_instrument = Some(FrozenInstrument { path, signature: cache.signature, end: cache.length_beats, wave });
                    }
                }
            }
            for (rc, path, wave) in region_caches {
                used.insert(path.clone());
                assets.insert(path, wave.clone());
                rt.audio.push(AudioAsset {
                    start: rc.start_beat,
                    end: rc.render_end_beat,
                    offset_seconds: 0.0,
                    edit: Default::default(),
                    wave,
                });
            }
            for clip in track.clips.iter().filter(|_| !frozen) {
                match &clip.content {
                    ClipContent::Audio { path, .. } => {
                        let path = if Path::new(path).is_absolute() {
                            PathBuf::from(path)
                        } else {
                            directory.join(path)
                        };
                        used.insert(path.clone());
                        let wave = if let Some(w) = assets.get(&path) {
                            Some(w.clone())
                        } else {
                            match load_wave(&path) {
                                Ok(w) => {
                                    let w = Arc::new(w);
                                    assets.insert(path.clone(), w.clone());
                                    Some(w)
                                }
                                Err(e) => {
                                    errors.push(format!("Track '{}' / '{}': {e}", track.name, clip.name));
                                    None
                                }
                            }
                        };
                        if let Some(wave) = wave {
                            rt.audio.push(AudioAsset {
                                start: clip.start_beat,
                                end: clip.start_beat + clip.length_beats,
                                offset_seconds: clip.source_offset_beats * 60.0 / project.bpm,
                                edit: clip.audio_edit,
                                wave,
                            });
                        }
                    }
                    ClipContent::Midi { .. } => {
                        if frozen_clip_ids.contains(&clip.id) {
                            continue;
                        }
                        let sequence_track = original_track
                            .external_drum_rack
                            .as_ref()
                            .filter(|rack| rack.enabled && rack.shared_instance)
                            .and_then(|rack| {
                                rack.bindings.iter().find_map(|binding| {
                                    crate::external_drum_rack::owned_pad(
                                        &project,
                                        original_track.id,
                                        binding,
                                    )
                                    .filter(|pad| pad.clips.iter().any(|lane| lane.id == clip.id))
                                    .map(|pad| pad.id)
                                })
                            })
                            .unwrap_or(track.id);
                        for note in clip.effective_notes() {
                            let abs_start = clip.start_beat + note.start_beat;
                            if frozen_section_ranges
                                .iter()
                                .any(|&(s, e)| abs_start >= s - 1e-9 && abs_start < e - 1e-9)
                            {
                                continue;
                            }
                            rt.events.push(MidiEvent {
                                beat: abs_start,
                                note: note.pitch,
                                velocity: note.velocity,
                                on: true,
                                voice_id: next_voice_id,
                                release_beat: abs_start + note.length_beats,
                                sequence_track,
                            });
                            rt.events.push(MidiEvent {
                                beat: abs_start + note.length_beats,
                                note: note.pitch,
                                velocity: 0.0,
                                on: false,
                                voice_id: next_voice_id,
                                release_beat: abs_start + note.length_beats,
                                sequence_track,
                            });
                            next_voice_id += 1;
                        }
                    }
                }
            }
            rt.events
                .sort_by(|a, b| a.beat.total_cmp(&b.beat).then(a.on.cmp(&b.on)));
            if keep && previous_events != rt.events {
                let before: HashMap<_, _> = previous_events
                    .iter()
                    .filter(|event| event.on)
                    .map(|event| (event.voice_id, event))
                    .collect();
                let after: HashMap<_, _> = rt
                    .events
                    .iter()
                    .filter(|event| event.on)
                    .map(|event| (event.voice_id, event))
                    .collect();
                let changed: std::collections::HashSet<_> = before
                    .iter()
                    .filter(|(id, event)| after.get(id) != Some(event))
                    .map(|(&id, _)| id)
                    .chain(
                        after
                            .iter()
                            .filter(|(id, event)| before.get(id) != Some(event))
                            .map(|(&id, _)| id),
                    )
                    .collect();
                rt.release_voices(&changed);
                // UI/controller messages arriving around a clip drag still
                // need to be processed in order. Losing their note-offs used
                // to leave audition voices sounding across successive edits.
                if let Some(voices) = &mut rt.chase_voices {
                    voices.extend(changed);
                } else if !rt.needs_chase {
                    rt.chase_voices = Some(changed);
                }
                rt.needs_chase = true;
            }
            if let Some(plugin) = &mut rt.plugin
                && let Err(e) = plugin.set_time_signature(
                    project.time_signature[0] as i32,
                    project.time_signature[1] as i32,
                )
            {
                errors.push(e);
            }
            if rt.frozen {
                // Frozen tracks render from their baked freeze asset and do not
                // retain sequence event or delay buffers.
                rt.events.clear();
                rt.events.shrink_to_fit();
                rt.delay.clear();
                rt.delay.shrink_to_fit();
            }
            self.tracks.push(rt);
        }
        assets.retain(|p, _| used.contains(p));
        assets.shrink_to_fit();
        self.assets = assets;
        self.tempo = project.tempo_timeline();
        if !same_project {
            self.master_effects.reset();
        }
        effect_transfers.adopt(MixerNode::Master, &mut self.master_effects)?;
        self.master_effects.update(
            &effective_project.master_effects,
            &directory,
            self.live_inputs_active,
            project.time_signature,
        )?;
        let mut old_buses = std::mem::take(&mut self.bus_effects);
        let old_bus_peaks = std::mem::take(&mut self.bus_meter_peaks);
        for bus in &effective_project.routing.buses {
            let prev_peak = if same_project {
                old_bus_peaks
                    .iter()
                    .find_map(|&(id, p)| (id == bus.id).then_some(p))
                    .unwrap_or([0.0; 2])
            } else {
                [0.0; 2]
            };
            let mut effects = if same_project {
                old_buses
                    .iter()
                    .position(|(id, _)| *id == bus.id)
                    .map(|index| old_buses.remove(index).1)
                    .unwrap_or_else(|| AudioRack::new(self.rate))
            } else {
                AudioRack::new(self.rate)
            };
            effect_transfers.adopt(MixerNode::Bus(bus.id), &mut effects)?;
            effects.update(
                &bus.effects,
                &directory,
                self.live_inputs_active,
                project.time_signature,
            )?;
            self.bus_effects.push((bus.id, effects));
            self.bus_meter_peaks.push((bus.id, prev_peak));
        }
        if project.routing.is_empty() {
            self.routing = None;
        } else if same_project {
            if let Some(routing) = &mut self.routing {
                routing.reconfigure(&effective_project)?;
            } else {
                self.routing = Some(routed_audio::RoutingRuntime::new(&effective_project)?);
            }
        } else {
            self.routing = Some(routed_audio::RoutingRuntime::new(&effective_project)?);
        }
        if let Err(error) = self.update_latency_compensation(false) {
            errors.push(error);
        }
        self.project = project;
        self.project_directory = directory;
        self.effective_project = effective_project;
        self.recording_mode = recording_mode;
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.join("\n"))
        }
    }
    fn poll_instrument_startups(&mut self) {
        let mut changed = false;
        let mut thaw_cache = false;
        let mut ready = Vec::new();
        for track in &mut self.tracks {
            let Some(pending) = &track.instrument_startup else {
                continue;
            };
            let current = track.track.plugin.as_ref().is_some_and(|reference| {
                pending.request.matches(
                    self.project.id,
                    track.track.id,
                    reference,
                    self.rate,
                    self.project.time_signature,
                )
            });
            if !current {
                track.instrument_startup.take();
                continue;
            }
            let Some(result) = pending.poll() else {
                continue;
            };
            let pending = track.instrument_startup.take().unwrap();
            let request = pending.request.clone();
            match result {
                Ok(loaded) => {
                    let outputs = loaded.plugin.output_ports();
                    track.base_state = loaded.base_state;
                    track.plugin = Some(loaded.plugin);
                    track.instrument_failure = None;
                    if track.frozen {
                        track.frozen = false;
                        track.audio.clear();
                        track.frozen_instrument = None;
                        thaw_cache = true;
                    }
                    // Notes held across sample construction enter at the current
                    // transport position; an obsolete loading position is never used.
                    track.needs_chase = true;
                    track.chase_voices = None;
                    ready.push(EngineEvent::InstrumentReady {
                        track_id: request.track_id,
                        path: request.reference.path,
                        class_id: request.reference.class_id,
                        outputs,
                    });
                    changed = true;
                }
                Err(error) => {
                    self.instrument_events.push(EngineEvent::InstrumentFailed {
                        track_id: request.track_id,
                        path: request.reference.path.clone(),
                        class_id: request.reference.class_id.clone(),
                        error,
                    });
                    // Ordinary fader/project updates must not restart a failed
                    // native load on every render turn. Changing its reference
                    // or replacing the instrument explicitly permits a retry.
                    track.instrument_failure = Some(request);
                }
            }
        }
        if thaw_cache {
            // Valid cached backing remains available during construction. Once
            // the live processor is ready, rebuild its events without the cache
            // so arrangement MIDI is never doubled with frozen audio.
            let project = self.project.clone();
            let directory = self.project_directory.clone();
            if let Err(error) = self.set_project(project, &directory) {
                self.instrument_events.push(EngineEvent::Message(error));
            }
        }
        if changed && let Err(error) = self.update_latency_compensation(false) {
            self.instrument_events.push(EngineEvent::Message(error));
        }
        for event in ready {
            if let EngineEvent::InstrumentReady {
                track_id,
                ref path,
                ref class_id,
                ..
            } = event
                && self.tracks.iter().any(|track| {
                    track.track.id == track_id
                        && track.plugin.is_some()
                        && track.track.plugin.as_ref().is_some_and(|reference| {
                            reference.path == *path && reference.class_id == *class_id
                        })
                })
            {
                self.instrument_events.push(event);
            }
        }
    }
    fn retry_failed_instrument(&mut self, track_id: Uuid) {
        if let Some(track) = self
            .tracks
            .iter_mut()
            .find(|track| track.track.id == track_id)
            && track.instrument_startup.is_none()
            && track.plugin.is_none()
        {
            track.instrument_failure = None;
        }
    }
    fn cancel_instrument_startups(&mut self) {
        for track in &mut self.tracks {
            track.instrument_startup.take();
        }
    }

    fn snapshot_waits_for_effects(&self, selected_track: Option<Uuid>) -> bool {
        if let Some(track) = selected_track {
            return self.tracks.iter().find(|candidate| candidate.track.id == track)
                .is_some_and(|track| track.effects.snapshot_pending());
        }
        self.master_effects.snapshot_pending()
            || self.tracks.iter().any(|track| track.effects.snapshot_pending())
            || self.bus_effects.iter().any(|(_, rack)| rack.snapshot_pending())
    }
    fn update_latency_compensation(&mut self, audition: bool) -> Result<(), String> {
        if let Some(routing) = &mut self.routing {
            let count = routing.plan.nodes.len();
            self.routing_source_latency.resize(count, 0);
            self.routing_source_latency.fill(0);
            self.routing_rack_latency.resize(count, 0);
            self.routing_rack_latency.fill(0);
            for (index, track) in self.tracks.iter().enumerate() {
                self.routing_source_latency[index] = track
                    .plugin
                    .as_ref()
                    .map_or(0, |plugin| plugin.latency_samples() as usize)
                    .saturating_add(track.drum_audio.as_ref().map_or(0, |mixer| mixer.latency));
                self.routing_rack_latency[index] = track.effects.latency_frames();
            }
            for (index, (_, rack)) in self.bus_effects.iter().enumerate() {
                self.routing_rack_latency[routing.plan.track_count + index] = rack.latency_frames();
            }
            self.routing_rack_latency[routing.plan.master] = self.master_effects.latency_frames();
            let tracks = &self.tracks;
            let buses = &self.bus_effects;
            let master = &self.master_effects;
            let track_count = routing.plan.track_count;
            let master_index = routing.plan.master;
            self.max_latency = routing.configure_latency(
                &self.routing_source_latency,
                &self.routing_rack_latency,
                self.rate,
                |node, effect| {
                    if node < track_count {
                        tracks[node].effects.latency_before(effect)
                    } else if node == master_index {
                        master.latency_before(effect)
                    } else {
                        buses[node - track_count].1.latency_before(effect)
                    }
                },
            )?;
            return Ok(());
        }
        let track_latency = |track: &RenderTrack| {
            track
                .plugin
                .as_ref()
                .map_or(0, |plugin| plugin.latency_samples() as usize)
                .saturating_add(track.drum_audio.as_ref().map_or(0, |mixer| mixer.latency))
                .saturating_add(track.effects.latency_frames())
        };
        let graph = graph_latency(
            self.tracks
                .iter()
                .map(|track| (track.track.muted, track_latency(track))),
            audition,
        );
        // The master follows the summed graph once. It contributes to export
        // trimming and preview drain, without delaying each track a second time.
        let total = graph.saturating_add(self.master_effects.latency_frames());
        if total > self.rate as usize * 2 {
            return Err("Audio graph latency exceeds the two-second compensation limit".into());
        }
        self.max_latency = total;
        for track in &mut self.tracks {
            let compensation = graph.saturating_sub(track_latency(track));
            if track.delay.len() != compensation {
                track.delay = std::iter::repeat_n([0.0; 2], compensation).collect();
            }
        }
        Ok(())
    }
    pub fn start_count_in(&mut self, request: Uuid, beats: f64) -> Result<(), String> {
        if !beats.is_finite() || beats <= 0.0 || beats > 64.0 {
            return Err("Count-in must contain more than zero and at most 64 beats".into());
        }
        self.cancel_count_in();
        self.preview = None;
        self.preview_drain = None;
        self.preview_finished_hold = false;
        self.playing = false;
        self.panic();
        self.click_left = 0;
        let frames_per_beat = 60.0 * self.rate as f64 / self.tempo.tempo_at(self.position);
        self.count_in = Some(CountIn {
            request,
            start_beat: self.position,
            beats,
            frames_per_beat,
            frames_per_click: frames_per_beat * self.project.meter_beat_length(),
            total_frames: (beats * frames_per_beat).round().max(1.0) as u64,
            rendered_frames: 0,
        });
        Ok(())
    }
    fn cancel_count_in(&mut self) {
        self.count_in = None;
        self.count_in_complete = None;
        self.click_left = 0;
    }
    fn count_in_beats_remaining(&self) -> f64 {
        self.count_in.as_ref().map_or(0.0, |count| {
            (count.beats - count.rendered_frames as f64 / count.frames_per_beat).max(0.0)
        })
    }
    pub fn play(&mut self) {
        self.cancel_count_in();
        self.preview_finished_hold = false;
        // Punching into MIDI/WAV recording while playback is already running
        // must not retrigger unchanged backing notes.
        if self.playing {
            return;
        }
        self.playing = true;
        self.chase = true;
    }
    pub fn pause(&mut self) {
        self.cancel_count_in();
        self.preview = None;
        self.preview_drain = None;
        self.playing = false;
        self.panic();
    }
    pub fn stop(&mut self) {
        self.cancel_count_in();
        self.preview = None;
        self.preview_drain = None;
        self.playing = false;
        self.panic();
        self.midi_recording_tracks.clear();
    }
    pub fn seek(&mut self, beat: f64) {
        self.cancel_count_in();
        self.preview = None;
        self.preview_drain = None;
        self.preview_finished_hold = false;
        self.position = beat.max(0.0);
        self.loop_wrapped = false;
        self.chase = true;
        self.panic();
        for t in &mut self.tracks {
            for frame in &mut t.delay {
                *frame = [0.0; 2];
            }
        }
    }
    pub fn panic(&mut self) {
        for track in &mut self.tracks {
            track.panic_source();
            track.pending.clear();
            track.audition_releases.clear();
            track.effects.reset();
            track.meter_peak = [0.0; 2];
            if let Some(mixer) = &mut track.drum_audio {
                mixer.reset();
            }
        }
        for (_, peak) in &mut self.bus_meter_peaks {
            *peak = [0.0; 2];
        }
        self.master_effects.reset();
        for (_, rack) in &mut self.bus_effects {
            rack.reset();
        }
        if let Some(routing) = &mut self.routing {
            routing.reset();
        }
    }

    pub fn track_meter_peak(&self, track_id: Uuid) -> Option<[f32; 2]> {
        let track = self.tracks.iter().find(|t| t.track.id == track_id)?;
        if track.suppressed_drum_lane {
            for parent in &self.tracks {
                if let Some(mixer) = &parent.drum_audio
                    && let Some(route) = mixer.routes.iter().find(|r| r.lane == track_id)
                {
                    return Some(route.meter_peak);
                }
            }
        }
        Some(track.meter_peak)
    }

    pub fn bus_meter_peak(&self, bus_id: Uuid) -> Option<[f32; 2]> {
        self.bus_meter_peaks
            .iter()
            .find_map(|&(id, peak)| (id == bus_id).then_some(peak))
    }

    fn publish_channel_meters(&self, shared: &Shared) {
        let track_n = self.tracks.len().min(MAX_METER_TRACKS);
        for (i, track) in self.tracks.iter().take(track_n).enumerate() {
            let peak = if track.suppressed_drum_lane {
                self.track_meter_peak(track.track.id)
                    .unwrap_or(track.meter_peak)
            } else {
                track.meter_peak
            };
            shared.track_meters.0[i].store(track.track.id, peak);
        }
        for slot in &shared.track_meters.0[track_n..] {
            slot.clear();
        }
        let bus_n = self.bus_meter_peaks.len().min(MAX_METER_BUSES);
        for (i, &(bus_id, peak)) in self.bus_meter_peaks.iter().take(bus_n).enumerate() {
            shared.bus_meters.0[i].store(bus_id, peak);
        }
        for slot in &shared.bus_meters.0[bus_n..] {
            slot.clear();
        }
        shared.channel_meters_active.store(true, Ordering::Release);
    }
    fn start_preview(&mut self, request: Uuid, start: f64, end: f64) -> Result<(), String> {
        if !start.is_finite() || !end.is_finite() || start < 0.0 || end <= start {
            return Err("Preview needs a finite, positive source span".into());
        }
        self.stop();
        self.seek(start);
        self.metronome = false;
        self.play();
        self.preview_complete = None;
        self.preview = Some((request, end));
        Ok(())
    }
    fn queue_live_note(&mut self, id: Uuid, note: u8, velocity: f32, on: bool) {
        self.route_live_note(id, note, velocity, on, false);
    }

    fn route_live_note(&mut self, id: Uuid, note: u8, velocity: f32, on: bool, audition: bool) {
        if note > 127 || !velocity.is_finite() || !(0.0..=1.0).contains(&velocity) {
            return;
        }
        let Some(original) = self.project.find_track(id) else {
            return;
        };
        let shared_source = original
            .external_drum_rack
            .as_ref()
            .filter(|rack| rack.enabled && rack.shared_instance)
            .filter(|_| crate::external_drum_rack::is_mt_track(original))
            .map(|_| original)
            .or_else(|| {
                let pad = original.external_drum_pad?;
                let source = self.project.find_track(pad.source_track)?;
                let rack = source.external_drum_rack.as_ref()?;
                (rack.enabled
                    && rack.shared_instance
                    && crate::external_drum_rack::is_mt_track(source)
                    && rack.bindings.iter().any(|binding| {
                        binding.track_id == id
                            && crate::external_drum_rack::owned_pad(
                                &self.project,
                                source.id,
                                binding,
                            )
                            .is_some()
                    }))
                .then_some(source)
            });
        if let Some(source) = shared_source {
            let rack = source.external_drum_rack.as_ref().expect("Shared rack");
            if on
                && original
                    .midi_input_note
                    .is_some_and(|filter| filter != note)
            {
                return;
            }
            let binding = rack.bindings.iter().find(|binding| {
                if source.id == id {
                    binding.input_note == note
                } else {
                    binding.track_id == id
                }
            });
            let pad = binding.and_then(|binding| {
                crate::external_drum_rack::owned_pad(&self.project, source.id, binding)
            });
            let any_pad_solo = rack.bindings.iter().any(|binding| {
                crate::external_drum_rack::owned_pad(&self.project, source.id, binding)
                    .is_some_and(|pad| pad.solo)
            });
            if on
                && (pad.is_some_and(|pad| pad.muted)
                    || (any_pad_solo && !pad.is_some_and(|pad| pad.solo)))
            {
                return;
            }
            let mapped = binding.map_or(note, |binding| binding.output_note);
            let target = source.id;
            // Parent keys and child-lane keys share one instrument, but each
            // owns its own live voice. Output remapping may give several keys
            // the same pitch; releasing one must not release another.
            let key = if id == source.id {
                i32::from(note)
            } else {
                128 + i32::from(binding.expect("Owned shared lane binding").input_note)
            };
            self.queue_identified_live_note_to(target, mapped, velocity, on, LIVE_NOTE_BASE + key, audition);
            return;
        }
        if let Some(rack) = original
            .external_drum_rack
            .as_ref()
            .filter(|rack| rack.enabled && crate::external_drum_rack::is_mt_track(original))
        {
            let routes: Vec<_> = rack
                .bindings
                .iter()
                .filter(|binding| binding.input_note == note)
                .filter_map(|binding| {
                    crate::external_drum_rack::owned_pad(&self.project, id, binding)
                        .map(|pad| (pad.id, binding.output_note))
                })
                .collect();
            for (pad, mapped) in routes {
                self.queue_live_note_to(pad, mapped, velocity, on, audition);
            }
            return;
        }
        if on
            && original
                .midi_input_note
                .is_some_and(|filter| filter != note)
        {
            return;
        }
        let mapped = original
            .external_drum_pad
            .as_ref()
            .and_then(|pad| {
                let parent = self.project.find_track(pad.source_track)?;
                if !crate::external_drum_rack::is_mt_track(parent) {
                    return None;
                }
                let rack = parent
                    .external_drum_rack
                    .as_ref()
                    .filter(|rack| rack.enabled)?;
                rack.bindings
                    .iter()
                    .find(|binding| {
                        binding.track_id == id
                            && binding.input_note == note
                            && crate::external_drum_rack::owned_pad(
                                &self.project,
                                parent.id,
                                binding,
                            )
                            .is_some()
                    })
                    .map(|binding| binding.output_note)
            })
            .unwrap_or(note);
        self.queue_live_note_to(id, mapped, velocity, on, audition);
    }
    fn queue_live_note_to(&mut self, id: Uuid, note: u8, velocity: f32, on: bool, audition: bool) {
        self.queue_identified_live_note_to(
            id,
            note,
            velocity,
            on,
            LIVE_NOTE_BASE + i32::from(note),
            audition,
        );
    }
    fn queue_identified_live_note_to(
        &mut self,
        id: Uuid,
        note: u8,
        velocity: f32,
        on: bool,
        voice_id: i32,
        audition: bool,
    ) {
        if let Some(track) = self.tracks.iter_mut().find(|track| track.track.id == id) {
            let voice_id = if audition { voice_id + (1 << 28) } else { voice_id };
            if audition {
                let duration = (self.rate as usize * 160 / 1000).max(1);
                track.audition_releases.insert(voice_id, (note, duration));
            }
            track.pending.push((
                PluginNoteEvent {
                    note,
                    velocity,
                    on,
                    offset: 0,
                },
                voice_id,
            ));
        }
    }
    fn external_drum_control_targets(&self, id: Uuid) -> Vec<Uuid> {
        if let Some(original) = self.project.find_track(id)
            && let Some(pad) = original.external_drum_pad
            && let Some(source) = self.project.find_track(pad.source_track)
            && crate::external_drum_rack::is_mt_track(source)
            && let Some(rack) = &source.external_drum_rack
            && rack.enabled
            && rack.shared_instance
            && rack.bindings.iter().any(|binding| {
                binding.track_id == id
                    && crate::external_drum_rack::owned_pad(&self.project, source.id, binding)
                        .is_some()
            })
        {
            return vec![source.id];
        }
        self.project
            .find_track(id)
            .filter(|track| crate::external_drum_rack::is_mt_track(track))
            .and_then(|track| track.external_drum_rack.as_ref())
            .filter(|rack| rack.enabled)
            .map(|rack| {
                if rack.shared_instance {
                    return vec![id];
                }
                rack.bindings
                    .iter()
                    .filter_map(|binding| {
                        crate::external_drum_rack::owned_pad(&self.project, id, binding)
                            .map(|pad| pad.id)
                    })
                    .collect()
            })
            .unwrap_or_else(|| vec![id])
    }
    fn control_change(&mut self, id: Uuid, controller: u8, value: u8) {
        for target in self.external_drum_control_targets(id) {
            if let Some(track) = self
                .tracks
                .iter_mut()
                .find(|track| track.track.id == target)
            {
                track.control_change(controller, value);
            }
        }
    }
    fn pitch_bend(&mut self, id: Uuid, value: u16) {
        for target in self.external_drum_control_targets(id) {
            if let Some(track) = self
                .tracks
                .iter_mut()
                .find(|track| track.track.id == target)
            {
                track.pitch_bend(value);
            }
        }
    }
    pub fn set_midi_recording_tracks(&mut self, tracks: HashSet<Uuid>) {
        let mut tracks = tracks;
        let pads: Vec<_> = tracks
            .iter()
            .flat_map(|id| {
                self.project
                    .find_track(*id)
                    .filter(|track| crate::external_drum_rack::is_mt_track(track))
                    .and_then(|track| track.external_drum_rack.as_ref())
                    .filter(|rack| rack.enabled)
                    .map(|rack| {
                        rack.bindings
                            .iter()
                            .filter_map(|binding| {
                                crate::external_drum_rack::owned_pad(&self.project, *id, binding)
                                    .map(|pad| pad.id)
                            })
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default()
            })
            .collect();
        tracks.extend(pads);
        for track in &mut self.tracks {
            let now_whole_track = tracks.contains(&track.track.id);
            let was_whole_track = self.midi_recording_tracks.contains(&track.track.id);
            let now_recording = |event: &MidiEvent| {
                tracks.contains(&track.track.id) || tracks.contains(&event.sequence_track)
            };
            let was_recording = |event: &MidiEvent| {
                self.midi_recording_tracks.contains(&track.track.id)
                    || self.midi_recording_tracks.contains(&event.sequence_track)
            };
            // Shared lanes have separate sequence voice IDs inside one source.
            // Entering capture releases that lane, preserving other lanes and
            // controller voices. Leaving capture chases only the affected IDs.
            let released: HashSet<_> = track
                .events
                .iter()
                .filter(|event| now_recording(event) && !was_recording(event))
                .map(|event| event.voice_id)
                .collect();
            let restored: HashSet<_> = track
                .events
                .iter()
                .filter(|event| was_recording(event) && !now_recording(event))
                .map(|event| event.voice_id)
                .collect();
            if !released.is_empty() || (now_whole_track && !was_whole_track) {
                track.release_voices(&released);
                track.delay.iter_mut().for_each(|frame| *frame = [0.0; 2]);
            }
            if now_whole_track && !was_whole_track {
                track.reset_sequenced_controls();
            }
            if was_whole_track && !now_whole_track {
                track.chase_controls = true;
                track.needs_chase = true;
                track.chase_voices = None;
            } else if !restored.is_empty() {
                if let Some(voices) = &mut track.chase_voices {
                    voices.extend(restored);
                } else if !track.needs_chase {
                    track.chase_voices = Some(restored);
                }
                track.needs_chase = true;
            }
        }
        self.midi_recording_tracks = tracks;
    }
    fn automation_stereo_gain_pan(gain: f32, pan: f32) -> [f32; 2] {
        let p = pan.clamp(-1.0, 1.0);
        let l = if p > 0.0 { 1.0 - p } else { 1.0 };
        let r = if p < 0.0 { 1.0 + p } else { 1.0 };
        [gain * l, gain * r]
    }

    fn volume_lane(lanes: &[crate::automation::AutomationLane]) -> Option<&crate::automation::AutomationLane> {
        lanes.iter().find(|lane| !lane.bypassed && !lane.points.is_empty()
            && lane.target == crate::automation::AutomationTarget::Volume)
    }

    fn apply_master_gain(
        lanes: &[crate::automation::AutomationLane],
        base: f32,
        beats: &[f64],
        frames: &mut [[f32; 2]],
        silent: &mut [bool],
    ) {
        let volume = Self::volume_lane(lanes);
        for ((frame, silent), &beat) in frames.iter_mut().zip(silent).zip(beats) {
            let gain = volume.map_or(base, |lane| lane.value_at(beat, base));
            *silent = gain == 0.0;
            frame[0] *= gain;
            frame[1] *= gain;
        }
    }

    fn compute_node_gains(
        lanes: &[crate::automation::AutomationLane],
        include_volume: bool,
        base_gain: f32,
        base_pan: f32,
        beats: &[f64],
        out: &mut [[f32; 2]],
    ) -> bool {
        let vol_lane = Self::volume_lane(lanes).filter(|_| include_volume);
        let pan_lane = lanes.iter().find(|lane| {
            !lane.bypassed
                && !lane.points.is_empty()
                && lane.target == crate::automation::AutomationTarget::Pan
        });
        if vol_lane.is_none() && pan_lane.is_none() {
            return false;
        }
        for (dst, &beat) in out.iter_mut().zip(beats.iter()) {
            let g = vol_lane.map_or(base_gain, |l| l.value_at(beat, base_gain));
            let p = pan_lane.map_or(base_pan, |l| l.value_at(beat, base_pan));
            *dst = Self::automation_stereo_gain_pan(g, p);
        }
        true
    }

    fn fill_send_samples(
        lanes: &[crate::automation::AutomationLane],
        bus_id: Uuid,
        base_gain: f32,
        beats: &[f64],
        out: &mut [f32],
    ) -> bool {
        let Some(lane) = lanes.iter().find(|lane| {
            !lane.bypassed
                && !lane.points.is_empty()
                && lane.target == crate::automation::AutomationTarget::Send { bus: bus_id }
        }) else {
            return false;
        };
        for (dst, &beat) in out.iter_mut().zip(beats.iter()) {
            *dst = lane.value_at(beat, base_gain);
        }
        true
    }

    fn render_chunk(
        &mut self,
        frames: usize,
        input: &[[f32; 2]],
        output: &mut [[f32; 2]],
    ) -> Result<(), String> {
        output[..frames].fill([0.0; 2]);
        let start_seconds = self.tempo.seconds_at_beat(self.position);
        let mut beats = [0.0; BLOCK + 1];
        for (index, beat) in beats.iter_mut().enumerate().take(frames + 1) {
            *beat = self
                .tempo
                .beat_at_seconds(start_seconds + index as f64 / self.rate as f64);
        }
        let end = beats[frames];
        let any_solo = self.tracks.iter().any(|t| t.track.solo);
        if let Some(routing) = &mut self.routing {
            routing.begin(frames);
        }
        let monitor_worker_mask = direct_monitoring::worker_source_mask(&self.effective_project);
        for (track_index, track) in self.tracks.iter_mut().enumerate() {
            if track.suppressed_drum_lane
                || (track.track.external_drum_pad.is_some()
                    && track.track.muted
                    && track.plugin.is_none()
                    && track.synth.is_none()
                    && track.audio.is_empty()
                    && track.track.effects.is_empty())
            {
                // The parent owns each configured bus processor and instance.
                continue;
            }
            let capturing_midi = self.midi_recording_tracks.contains(&track.track.id);
            let audible = !track.track.muted && (!any_solo || track.track.solo);
            let mut left = [0.0_f32; BLOCK];
            let mut right = [0.0_f32; BLOCK];
            if track.plugin.is_some() || track.synth.is_some() {
                if self.playing && !capturing_midi {
                    track.schedule_controls(self.position, end, frames, self.rate, &self.tempo, self.chase);
                } else {
                    track.pending_controls.clear();
                }
                let mut events = std::mem::take(&mut track.pending);
                track.audition_releases.retain(|&voice, (pitch, remaining)| {
                    if *remaining >= frames {
                        *remaining -= frames;
                        return true;
                    }
                    events.push((PluginNoteEvent { note: *pitch, velocity: 0.0, on: false, offset: *remaining }, voice));
                    false
                });
                if self.playing && !capturing_midi {
                    if self.chase || track.needs_chase {
                        for note in track.events.iter().filter(|note| {
                            note.on
                                && note.beat < self.position
                                && note.release_beat > self.position
                                && !self.midi_recording_tracks.contains(&note.sequence_track)
                                && (self.chase
                                    || track
                                        .chase_voices
                                        .as_ref()
                                        .is_none_or(|voices| voices.contains(&note.voice_id)))
                        }) {
                            events.push((
                                PluginNoteEvent {
                                    note: note.note,
                                    velocity: note.velocity,
                                    on: true,
                                    offset: 0,
                                },
                                note.voice_id,
                            ));
                        }
                    }
                    let first = track.events.partition_point(|e| e.beat < self.position);
                    for event in track.events[first..].iter().take_while(|e| e.beat < end) {
                        if self.midi_recording_tracks.contains(&event.sequence_track) {
                            continue;
                        }
                        events.push((
                            PluginNoteEvent {
                                note: event.note,
                                velocity: event.velocity,
                                on: event.on,
                                offset: (self.tempo.seconds_between(self.position, event.beat)
                                    * self.rate as f64)
                                    .round()
                                    .clamp(0.0, (frames - 1) as f64)
                                    as usize,
                            },
                            event.voice_id,
                        ));
                    }
                }
                if let Some(plugin) = &mut track.plugin {
                    plugin.configure_host_release(track.track.host_release)?;
                    plugin.queue_midi_controls(&track.pending_controls)?;
                    plugin.process_identified_at_beat(
                        &mut left[..frames],
                        &mut right[..frames],
                        &events,
                        self.tempo.tempo_at(self.position),
                        (start_seconds * self.rate as f64).round() as i64,
                        self.position,
                        self.playing,
                    )?;
                    track.source_note_seen |= events
                        .iter()
                        .any(|(event, _)| event.on && event.velocity > 0.0);
                    if is_bbc_track(&track.track) {
                        // Only the sampler's output proves its content is
                        // ready; another audio asset on the track cannot.
                        for value in left[..frames].iter().chain(&right[..frames]) {
                            track.source_peak = track.source_peak.max(value.abs());
                        }
                    }
                    if let Some(mixer) = &mut track.drum_audio {
                        mixer.transport = (
                            self.tempo.tempo_at(self.position),
                            (start_seconds * self.rate as f64).round() as i64,
                            self.position,
                            self.playing,
                        );
                        let peak = mixer.mix_outputs(
                            &mut left[..frames],
                            &mut right[..frames],
                            plugin.output_bus_count(),
                            |bus, left, right| plugin.copy_output_bus(bus, left, right),
                        )?;
                        track.source_peak = track.source_peak.max(peak);
                    } else if let Some(routing) = &mut self.routing {
                        let peak = routing.capture_instrument_outputs(track_index, frames, |port, left, right| {
                            if port < plugin.output_bus_count() {
                                plugin.copy_output_bus(port, left, right)?;
                            }
                            Ok(())
                        })?;
                        track.source_peak = track.source_peak.max(peak);
                    }
                } else if let Some(synth) = &mut track.synth {
                    synth.process(&mut left[..frames], &mut right[..frames], &events, &track.pending_controls);
                }
                // Reuse the event allocation across timeline/live MIDI blocks.
                // Dropping it here repeatedly allocated on the render worker.
                events.clear();
                track.pending = events;
            }
            if self.playing && !capturing_midi {
                track.needs_chase = false;
                track.chase_voices = None;
            }
            if self.playing && !capturing_midi {
                if let Some(cache) = &track.frozen_instrument {
                    let count = beats[..frames].partition_point(|beat| *beat < cache.end);
                    cache.wave.fill(0, start_seconds, self.rate, &mut left[..count], &mut right[..count]);
                    if let Some(routing) = &mut self.routing {
                        routing.capture_instrument_outputs(track_index, count, |port, left, right| {
                            cache.wave.fill(port, start_seconds, self.rate, left, right);
                            Ok(())
                        })?;
                    }
                }
                for asset in &track.audio {
                    // Most clips in a long arrangement do not overlap this
                    // block. Reject them once instead of visiting every frame.
                    // Use the actual first/last sample beats so half-open clip
                    // boundaries retain exactly the original sample selection.
                    if beats[frames - 1] < asset.start || beats[0] >= asset.end {
                        continue;
                    }
                    let asset_start_seconds = self.tempo.seconds_at_beat(asset.start);
                    let gain = asset.edit.gain();
                    for i in 0..frames {
                        let beat = beats[i];
                        if beat < asset.start || beat >= asset.end {
                            continue;
                        }
                        let source_seconds = start_seconds + i as f64 / self.rate as f64
                            - asset_start_seconds + asset.offset_seconds;
                        let src = source_seconds * asset.wave.sample_rate as f64;
                        let idx = src.floor() as usize;
                        let frac = (src - idx as f64) as f32;
                        if let Some(a) = asset.wave.samples.get(idx) {
                            let b = asset.wave.samples.get(idx + 1).unwrap_or(a);
                            let level = gain * asset.edit.envelope(source_seconds);
                            left[i] += (a[0] + (b[0] - a[0]) * frac) * level;
                            right[i] += (a[1] + (b[1] - a[1]) * frac) * level;
                        }
                    }
                }
            }
            if track.track.armed
                && track.track.monitor
                && track.track.kind != TrackKind::Midi
                && (!self.direct_monitoring
                    || direct_monitoring::uses_worker_effects_for_mask(
                        &self.effective_project.tracks[track_index],
                        monitor_worker_mask,
                    ))
            {
                for i in 0..frames.min(input.len()) {
                    let routed = track
                        .track
                        .audio_input
                        .unwrap_or(AudioInputSource::Stereo)
                        .route_raw_samples(input[i]);
                    left[i] += routed[0];
                    right[i] += routed[1];
                }
            }
            if crate::external_drum_rack::is_mt_track(&track.track) && !track.frozen {
                for value in left[..frames].iter().chain(&right[..frames]) {
                    track.source_peak = track.source_peak.max(value.abs());
                }
            }
            let pan = track.track.pan.clamp(-1.0, 1.0);
            let l = if pan > 0.0 { 1.0 - pan } else { 1.0 };
            let r = if pan < 0.0 { 1.0 + pan } else { 1.0 };
            let mut processed = [[0.0_f32; 2]; BLOCK];
            for i in 0..frames {
                processed[i] = [left[i], right[i]];
            }
            if let Some(routing) = &mut self.routing {
                routing.add_raw(track_index, &processed[..frames]);
                continue;
            }
            track.effects.process_with_automation(
                &mut processed[..frames],
                |_, _| false,
                &track.track.automation,
                &beats[..frames],
                self.tempo.tempo_at(self.position),
                (start_seconds * self.rate as f64).round() as i64,
                self.position,
                self.playing,
            )?;
            let mut auto_gains = [[track.track.gain * l, track.track.gain * r]; BLOCK];
            let has_auto_gains = Self::compute_node_gains(
                &track.track.automation,
                true,
                track.track.gain,
                track.track.pan,
                &beats[..frames],
                &mut auto_gains[..frames],
            );
            let mut block_peak = [0.0_f32; 2];
            for i in 0..frames {
                let frame = processed[i];
                let delayed = if track.delay.is_empty() {
                    frame
                } else {
                    let delayed = track.delay.pop_front().unwrap_or([0.0; 2]);
                    track.delay.push_back(frame);
                    delayed
                };
                if audible {
                    let [gl, gr] = if has_auto_gains {
                        auto_gains[i]
                    } else {
                        [track.track.gain * l, track.track.gain * r]
                    };
                    let contribution = [delayed[0] * gl, delayed[1] * gr];
                    if contribution[0].is_finite() {
                        block_peak[0] = block_peak[0].max(contribution[0].abs());
                    }
                    if contribution[1].is_finite() {
                        block_peak[1] = block_peak[1].max(contribution[1].abs());
                    }
                    processed[i] = contribution;
                    output[i][0] += contribution[0];
                    output[i][1] += contribution[1];
                    if let Some(capture) = &mut self.mix_capture
                        && let Some(stem) = &mut capture.tracks[track_index]
                    {
                        let aligned = if stem.master_delay.is_empty() {
                            contribution
                        } else {
                            stem.master_delay.push_back(contribution);
                            stem.master_delay.pop_front().unwrap_or([0.0; 2])
                        };
                        stem.frames[capture.offset + i] = aligned;
                    }
                }
            }
            if audible && let Some(tap) = &track.spectrum { tap.send(&processed[..frames], self.rate); }
            track.meter_peak = smooth_meter_peak(track.meter_peak, block_peak, frames, self.rate);
        }
        let mut master_silent = [false; BLOCK];
        if let Some(routing) = &mut self.routing {
            for ordinal in 0..routing.plan.order.len() {
                let index = routing.plan.order[ordinal];
                let node = routing.plan.nodes[index];
                let mut block = routing.input(index, frames);
                if node == MixerNode::Master {
                    Self::apply_master_gain(
                        &self.effective_project.master_automation,
                        self.project.master_gain,
                        &beats[..frames],
                        &mut block[..frames],
                        &mut master_silent[..frames],
                    );
                }
                let node_auto: &[crate::automation::AutomationLane] = match node {
                    MixerNode::Track(_) => &self.effective_project.tracks[index].automation,
                    MixerNode::Bus(bus_id) => self
                        .effective_project
                        .routing
                        .find_bus(bus_id)
                        .map(|b| b.automation.as_slice())
                        .unwrap_or(&[]),
                    MixerNode::Master => &self.effective_project.master_automation,
                };
                let rack = match node {
                    MixerNode::Track(_) => &mut self.tracks[index].effects,
                    MixerNode::Bus(_) => &mut self.bus_effects[index - routing.plan.track_count].1,
                    MixerNode::Master => &mut self.master_effects,
                };
                rack.process_with_automation(
                    &mut block[..frames],
                    |effect, key| routing.key(index, effect, key),
                    node_auto,
                    &beats[..frames],
                    self.tempo.tempo_at(self.position),
                    (start_seconds * self.rate as f64).round() as i64,
                    self.position,
                    self.playing,
                )?;
                let (base_gain, base_pan) = match node {
                    MixerNode::Track(_) => (
                        self.tracks[index].track.gain,
                        self.tracks[index].track.pan,
                    ),
                    MixerNode::Bus(bus_id) => self
                        .effective_project
                        .routing
                        .find_bus(bus_id)
                        .map_or((1.0, 0.0), |b| (b.gain, b.pan)),
                    MixerNode::Master => (1.0, 0.0),
                };
                let mut auto_node_gains = [[1.0_f32; 2]; BLOCK];
                let has_auto_node_gains = Self::compute_node_gains(
                    node_auto,
                    node != MixerNode::Master,
                    base_gain,
                    base_pan,
                    &beats[..frames],
                    &mut auto_node_gains[..frames],
                );
                routing.finish_captured_automated(
                    index,
                    &block[..frames],
                    has_auto_node_gains.then_some(&auto_node_gains[..frames]),
                    |bus_id, base_send, send_out| {
                        Self::fill_send_samples(
                            node_auto,
                            bus_id,
                            base_send,
                            &beats[..frames],
                            send_out,
                        )
                    },
                    |source, i, contribution| {
                        if let Some(capture) = &mut self.mix_capture
                            && let Some(stem) = capture.tracks.get_mut(source).and_then(Option::as_mut)
                        {
                            let aligned = if stem.master_delay.is_empty() {
                                contribution
                            } else {
                                stem.master_delay.push_back(contribution);
                                stem.master_delay.pop_front().unwrap_or([0.0; 2])
                            };
                            stem.frames[capture.offset + i][0] += aligned[0];
                            stem.frames[capture.offset + i][1] += aligned[1];
                        }
                    },
                );
            }
            for (node_idx, &node) in routing.plan.nodes.iter().enumerate() {
                let mut block_peak = [0.0_f32; 2];
                for frame in &routing.output(node_idx)[..frames] {
                    if frame[0].is_finite() {
                        block_peak[0] = block_peak[0].max(frame[0].abs());
                    }
                    if frame[1].is_finite() {
                        block_peak[1] = block_peak[1].max(frame[1].abs());
                    }
                }
                match node {
                    MixerNode::Track(_) => {
                        if let Some(track) = self.tracks.get_mut(node_idx) {
                            if let Some(tap) = &track.spectrum { tap.send(&routing.output(node_idx)[..frames], self.rate); }
                            track.meter_peak = smooth_meter_peak(
                                track.meter_peak,
                                block_peak,
                                frames,
                                self.rate,
                            );
                        }
                    }
                    MixerNode::Bus(bus_id) => {
                        if let Some((_, prev)) =
                            self.bus_meter_peaks.iter_mut().find(|(id, _)| *id == bus_id)
                        {
                            *prev = smooth_meter_peak(*prev, block_peak, frames, self.rate);
                        }
                    }
                    MixerNode::Master => {}
                }
            }
            output[..frames].copy_from_slice(&routing.output(routing.plan.master)[..frames]);
        } else {
            for (_, prev) in &mut self.bus_meter_peaks {
                *prev = smooth_meter_peak(*prev, [0.0; 2], frames, self.rate);
            }
        }
        // Timing cues bypass creative master processing: a full-wet delay must
        // never move the recording count-in or metronome clicks to a later beat.
        let mut cue = [0.0_f32; BLOCK];
        if let Some(count) = &mut self.count_in {
            for (i, cue_sample) in cue.iter_mut().enumerate().take(frames) {
                let sample = count.rendered_frames + i as u64;
                let beat = (sample as f64 / count.frames_per_click).floor();
                let previous = (sample.saturating_sub(1) as f64 / count.frames_per_click).floor();
                if sample == 0 || beat != previous {
                    self.click_left = (self.rate as f32 * 0.025) as u32;
                }
                if self.click_left > 0 {
                    let t = self.click_left as f32 / self.rate as f32;
                    let click = (t * 1400.0 * std::f32::consts::TAU).sin()
                        * 0.15
                        * (self.click_left as f32 / (self.rate as f32 * 0.025));
                    *cue_sample += click;
                    self.click_left -= 1;
                }
            }
            count.rendered_frames += frames as u64;
        } else if self.metronome && self.playing {
            let unit = self.project.meter_beat_length();
            for (i, cue_sample) in cue.iter_mut().enumerate().take(frames) {
                // The current sample owns grid boundaries in [start, end).
                let start = (beats[i] / unit - 1e-9).ceil();
                let end = (beats[i + 1] / unit - 1e-9).ceil();
                if start != end {
                    self.click_left = (self.rate as f32 * 0.025) as u32;
                }
                if self.click_left > 0 {
                    let t = self.click_left as f32 / self.rate as f32;
                    let click = (t * 1400.0 * std::f32::consts::TAU).sin()
                        * 0.15
                        * (self.click_left as f32 / (self.rate as f32 * 0.025));
                    *cue_sample += click;
                    self.click_left -= 1;
                }
            }
        }
        if self.routing.is_none() {
            Self::apply_master_gain(
                &self.effective_project.master_automation,
                self.project.master_gain,
                &beats[..frames],
                &mut output[..frames],
                &mut master_silent[..frames],
            );
            self.master_effects.process_with_automation(
                &mut output[..frames],
                |_, _| false,
                &self.effective_project.master_automation,
                &beats[..frames],
                self.tempo.tempo_at(self.position),
                (start_seconds * self.rate as f64).round() as i64,
                self.position,
                self.playing,
            )?;
            let mut master_gains = [[1.0_f32; 2]; BLOCK];
            let has_master_gain_pan = Self::compute_node_gains(
                &self.effective_project.master_automation,
                false,
                1.0,
                0.0,
                &beats[..frames],
                &mut master_gains[..frames],
            );
            if has_master_gain_pan {
                for (frame, &[gl, gr]) in output[..frames].iter_mut().zip(&master_gains[..frames]) {
                    frame[0] *= gl;
                    frame[1] *= gr;
                }
            }
        }
        if let Some(capture) = &mut self.mix_capture {
            capture.nonfinite_master |= output[..frames]
                .iter()
                .flatten()
                .any(|value| !value.is_finite());
        }
        for (i, f) in output[..frames].iter_mut().enumerate() {
            // A zero Master fader also silences tails already inside its inserts.
            if master_silent[i] {
                *f = [0.0; 2];
                continue;
            }
            for v in f {
                *v += cue[i] * self.project.master_gain;
                *v = if v.is_finite() {
                    let mixed = *v;
                    if self.limit_output {
                        mixed.clamp(-1.0, 1.0)
                    } else {
                        mixed
                    }
                } else {
                    0.0
                };
            }
        }
        if self.playing {
            self.position = end;
        }
        if self.playing {
            self.chase = false;
        }
        Ok(())
    }
    pub fn render(&mut self, input: &[[f32; 2]], output: &mut [[f32; 2]]) -> Result<(), String> {
        if let Some(capture) = &mut self.mix_capture {
            if output.len() > BLOCK {
                return Err("Mix capture blocks exceed the offline block size".into());
            }
            capture.offset = 0;
            capture.nonfinite_master = false;
            for stem in capture.tracks.iter_mut().flatten() {
                stem.frames.fill([0.0; 2]);
            }
        }
        self.count_in_complete = None;
        self.preview_complete = None;
        let audition =
            self.preview.is_some() || self.preview_drain.is_some() || self.preview_finished_hold;
        self.update_latency_compensation(audition)?;
        let mut offset = 0;
        while offset < output.len() {
            let mut len = (output.len() - offset).min(BLOCK);
            if let Some((_, remaining)) = self.preview_drain {
                len = len.min(remaining);
            }
            if self.playing
                && let Some((_, end)) = self.preview
            {
                let until = (self.tempo.seconds_between(self.position, end) * self.rate as f64)
                    .ceil()
                    .max(1.0) as usize;
                len = len.min(until);
            }
            if let Some(count) = &self.count_in {
                len = len.min((count.total_frames - count.rendered_frames) as usize);
            }
            if self.playing
                && let Some([start, end]) = self.project.loop_region
                && end > start
            {
                if self.position >= end {
                    self.seek(start);
                    self.loop_wrapped = true;
                }
                let frames_until = (self.tempo.seconds_between(self.position, end)
                    * self.rate as f64)
                    .ceil()
                    .max(1.0) as usize;
                len = len.min(frames_until);
            }
            if self.playing
                && let Some(boundary) = self.tempo.next_tempo_boundary(self.position)
            {
                let until = (self.tempo.seconds_between(self.position, boundary) * self.rate as f64)
                    .ceil()
                    .max(1.0) as usize;
                len = len.min(until);
            }
            let input = &input[offset.min(input.len())..(offset + len).min(input.len())];
            self.render_chunk(len, input, &mut output[offset..offset + len])?;
            if let Some(capture) = &mut self.mix_capture {
                capture.offset += len;
            }
            offset += len;
            if let Some((request, remaining)) = self.preview_drain {
                let remaining = remaining.saturating_sub(len);
                if remaining == 0 {
                    self.pause();
                    self.preview_complete = Some(request);
                    self.preview_finished_hold = true;
                    output[offset..].fill([0.0; 2]);
                    break;
                }
                self.preview_drain = Some((request, remaining));
                continue;
            }
            if let Some((request, end)) = self.preview
                && self.position >= end - 1e-10
            {
                self.position = end;
                if self.max_latency > 0 {
                    self.preview = None;
                    self.playing = false;
                    for track in &mut self.tracks {
                        track.panic_source();
                        track.pending.clear();
                        track.audition_releases.clear();
                    }
                    self.preview_drain = Some((request, self.max_latency));
                    continue;
                }
                self.pause();
                self.preview_complete = Some(request);
                self.preview_finished_hold = true;
                output[offset..].fill([0.0; 2]);
                break;
            }
            if self
                .count_in
                .as_ref()
                .is_some_and(|count| count.rendered_frames >= count.total_frames)
            {
                let count = self.count_in.take().expect("Completed count-in exists");
                self.count_in_complete = Some(CountInBoundary {
                    request: count.request,
                    start_beat: count.start_beat,
                    offset,
                });
                self.click_left = 0;
                self.playing = true;
                self.chase = true;
            }
        }
        if self.preview_finished_hold && self.preview_complete.is_none() {
            // Continue servicing plug-ins while the UI is busy, but release
            // tails must not escape the audition's sample-clock endpoint.
            output.fill([0.0; 2]);
        }
        Ok(())
    }
}

struct Recording {
    threads: Vec<JoinHandle<()>>,
    initial_drops: u64,
    capture_start: CaptureStart,
    stop_requested_at: Option<std::time::Instant>,
}

struct RecordingSink {
    id: Uuid,
    targets: Vec<RecordingTargetSink>,
    cutoff: Option<std::time::Instant>,
    fallback_scheduled: bool,
}

struct RecordingTargetSink {
    track_id: Uuid,
    source: AudioInputSource,
    sender: Sender<Vec<[f32; 2]>>,
    failed: Arc<AtomicBool>,
}

#[derive(Clone, Copy)]
enum CaptureStart {
    Immediate,
    CountIn(Uuid),
    At(std::time::Instant),
}
impl CaptureStart {
    fn accepts(self, at: std::time::Instant) -> bool {
        match self {
            Self::Immediate => true,
            Self::CountIn(_) => false,
            Self::At(start) => at >= start,
        }
    }
}

fn validate_recording_targets(
    targets: &[AudioRecordTarget],
    start: f64,
    channels: u32,
) -> Result<(), String> {
    if targets.is_empty() {
        return Err("Arm an audio track before recording".into());
    }
    if !start.is_finite() || start < 0.0 {
        return Err("Invalid recording start".into());
    }
    let mut tracks = HashSet::new();
    let mut paths = HashSet::new();
    for target in targets {
        if !tracks.insert(target.track_id) || !paths.insert(target.path.clone()) {
            return Err("Recording targets must have unique tracks and WAV paths".into());
        }
        if channels > 0 && !target.input_source.is_available(channels) {
            return Err(format!(
                "Recording source {:?} is unavailable on this input device",
                target.input_source
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
fn start_recording_writer(
    track: Uuid,
    path: PathBuf,
    start: f64,
    rate: u32,
    capture_start: CaptureStart,
    shared: &Shared,
    events: &Sender<EngineEvent>,
) -> Result<Recording, String> {
    start_recording_writers(
        vec![AudioRecordTarget {
            track_id: track,
            path,
            input_source: AudioInputSource::Stereo,
        }],
        start,
        rate,
        capture_start,
        shared,
        events,
    )
}

fn start_recording_writers(
    targets: Vec<AudioRecordTarget>,
    start: f64,
    rate: u32,
    capture_start: CaptureStart,
    shared: &Shared,
    events: &Sender<EngineEvent>,
) -> Result<Recording, String> {
    validate_recording_targets(&targets, start, 0)?;
    let mut prepared = Vec::new();
    // No thread, preview or sender is published until every WAV has opened.
    for target in targets {
        let mut created_target = false;
        let result = (|| {
            let file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&target.path)
                .map_err(|error| format!("Cannot record {}: {error}", target.path.display()))?;
            created_target = true;
            let writer = hound::WavWriter::new(
                std::io::BufWriter::new(file),
                hound::WavSpec {
                    channels: target.input_source.channels(),
                    sample_rate: rate,
                    bits_per_sample: 32,
                    sample_format: hound::SampleFormat::Float,
                },
            )
            .map_err(|error| format!("Cannot create WAV: {error}"))?;
            Ok::<_, String>(writer)
        })();
        match result {
            Ok(writer) => prepared.push((target, writer)),
            Err(error) => {
                if created_target {
                    let _ = std::fs::remove_file(&target.path);
                }
                for (created, writer) in prepared {
                    drop(writer);
                    let _ = std::fs::remove_file(created.path);
                }
                return Err(error);
            }
        }
    }
    let published = Arc::new(AtomicBool::new(false));
    let mut workers = Vec::new();
    let mut sinks = Vec::new();
    let mut previews = Vec::new();
    let paths: Vec<_> = prepared
        .iter()
        .map(|(target, _)| target.path.clone())
        .collect();
    let mut prepared = prepared.into_iter();
    while let Some((target, mut writer)) = prepared.next() {
        let (tx, rx) = bounded::<Vec<[f32; 2]>>((rate as usize / BLOCK * 4).max(1));
        let tx_events = events.clone();
        let committed = published.clone();
        let failed = Arc::new(AtomicBool::new(false));
        let writer_failed = failed.clone();
        let track_id = target.track_id;
        let channels = target.input_source.channels();
        let path = target.path.clone();
        let worker = thread::Builder::new()
            .name("daw-wav-writer".into())
            .spawn(move || {
                let mut frames = 0_u64;
                let mut failure = None;
                for chunk in rx {
                    for frame in chunk {
                        let result = writer.write_sample(frame[0]).and_then(|_| {
                            if channels == 2 {
                                writer.write_sample(frame[1])
                            } else {
                                Ok(())
                            }
                        });
                        if let Err(error) = result {
                            failure = Some(error.to_string());
                            break;
                        }
                        frames += 1;
                    }
                    if failure.is_some() {
                        break;
                    }
                }
                if let Err(error) = writer.finalize() {
                    failure = Some(error.to_string());
                }
                if !committed.load(Ordering::Acquire) {
                    return;
                }
                if let Some(error) = failure {
                    writer_failed.store(true, Ordering::Release);
                    let _ = tx_events.send(EngineEvent::RecordingFailed { track_id, error });
                } else {
                    let _ = tx_events.send(EngineEvent::RecordingComplete {
                        track_id,
                        path,
                        start_beat: start,
                        frames,
                    });
                }
            });
        match worker {
            Ok(worker) => workers.push(worker),
            Err(error) => {
                drop(sinks);
                drop(tx);
                drop(prepared);
                for worker in workers {
                    let _ = worker.join();
                }
                for path in paths {
                    let _ = std::fs::remove_file(path);
                }
                return Err(format!("Cannot start WAV writer: {error}"));
            }
        }
        sinks.push(RecordingTargetSink {
            track_id,
            source: target.input_source,
            sender: tx,
            failed,
        });
        previews.push(AudioRecordingPreview::new(track_id, start, rate));
    }
    published.store(true, Ordering::Release);
    *shared.recording_preview.lock().unwrap() = previews.first().cloned();
    *shared.recording_previews.lock().unwrap() = previews;
    *shared.recording_sender.lock().unwrap() = Some(RecordingSink {
        id: Uuid::new_v4(),
        targets: sinks,
        cutoff: None,
        fallback_scheduled: false,
    });
    Ok(Recording {
        threads: workers,
        initial_drops: shared.input_drops.load(Ordering::Relaxed),
        capture_start,
        stop_requested_at: None,
    })
}

struct ControllerQuery<T> {
    track_id: Uuid,
    instance_id: Uuid,
    reference: crate::model::PluginRef,
    result: Receiver<Result<T, String>>,
    started: std::time::Instant,
}

struct StateSnapshot {
    queries: Vec<ControllerQuery<Vec<u8>>>,
    failures: Vec<String>,
    effects: effect_control::EffectSnapshot,
}

#[derive(Clone, Copy)]
enum SnapshotScope {
    Project,
    TrackEffects(Uuid),
    Instrument(Uuid),
}

fn poll_controller_query<T>(query: &ControllerQuery<T>) -> Option<Result<T, String>> {
    match query.result.try_recv() {
        Ok(result) => Some(result),
        Err(crossbeam_channel::TryRecvError::Disconnected) => {
            Some(Err("VST controller query disconnected".into()))
        }
        Err(crossbeam_channel::TryRecvError::Empty)
            if query.started.elapsed() > Duration::from_secs(10) =>
        {
            Some(Err("VST controller query timed out after 10 seconds".into()))
        }
        Err(crossbeam_channel::TryRecvError::Empty) => None,
    }
}
fn disconnect_recording_writer(shared: &Shared) {
    shared.recording_sender.lock().unwrap().take();
}

/// Publish the cutoff before the render worker can consume more input. Only
/// the first request for this take needs an independent finalization fallback.
fn request_recording_stop(shared: &Shared, cutoff: std::time::Instant) -> Option<Uuid> {
    let mut sink = shared.recording_sender.lock().unwrap();
    let sink = sink.as_mut()?;
    sink.cutoff = Some(sink.cutoff.map_or(cutoff, |previous| previous.min(cutoff)));
    if sink.fallback_scheduled {
        return None;
    }
    sink.fallback_scheduled = true;
    Some(sink.id)
}

fn disconnect_stopped_recording(shared: &Shared, id: Uuid) {
    let mut sink = shared.recording_sender.lock().unwrap();
    if sink
        .as_ref()
        .is_some_and(|sink| sink.id == id && sink.cutoff.is_some())
    {
        sink.take();
        shared.recording.store(false, Ordering::Relaxed);
        shared.recording_preview.lock().unwrap().take();
        shared.recording_previews.lock().unwrap().clear();
    }
}
fn finish_recording(recording: &mut Option<Recording>, shared: &Shared) {
    disconnect_recording_writer(shared);
    if let Some(record) = recording.take() {
        for writer in record.threads {
            let _ = writer.join();
        }
    }
    shared.recording.store(false, Ordering::Relaxed);
    shared.recording_preview.lock().unwrap().take();
    shared.recording_previews.lock().unwrap().clear();
}
fn fail_worker_count_in(
    renderer: &mut Renderer,
    recording: &mut Option<Recording>,
    shared: &Shared,
    events: &Sender<EngineEvent>,
    error: &str,
) {
    let request = renderer
        .count_in
        .as_ref()
        .map(|count| count.request)
        .or_else(|| {
            renderer
                .count_in_complete
                .as_ref()
                .map(|boundary| boundary.request)
        })
        .or_else(|| {
            recording.as_ref().and_then(|record| {
                if let CaptureStart::CountIn(request) = record.capture_start {
                    Some(request)
                } else {
                    None
                }
            })
        });
    if let Some(request) = request {
        renderer.stop();
        finish_recording(recording, shared);
        shared.playing.store(false, Ordering::Relaxed);
        shared
            .count_in_beats_remaining
            .store(0.0_f64.to_bits(), Ordering::Relaxed);
        let _ = events.send(EngineEvent::CountInFailed {
            request,
            error: error.into(),
        });
    }
}
struct LoopbackProbeSession {
    request: Uuid,
    probe: Vec<f32>,
    pre_silence_remaining: usize,
    emit_offset: usize,
    reference_play_at: Option<std::time::Instant>,
    expected_audible_at: Option<std::time::Instant>,
    captured: Vec<[f32; 2]>,
    captured_instants: Vec<std::time::Instant>,
    max_capture_frames: usize,
    deadline: std::time::Instant,
}

impl LoopbackProbeSession {
    fn new(request: Uuid, rate: u32) -> Self {
        let rate = rate.max(8_000);
        let probe = crate::recording_timing::generate_loopback_probe_pulse(rate);
        Self {
            request,
            probe,
            pre_silence_remaining: BLOCK,
            emit_offset: 0,
            reference_play_at: None,
            expected_audible_at: None,
            captured: Vec::with_capacity(rate as usize),
            captured_instants: Vec::with_capacity(rate as usize),
            max_capture_frames: (rate as usize * 3) / 2,
            deadline: std::time::Instant::now() + Duration::from_millis(2_500),
        }
    }

    fn fill_output(
        &mut self,
        output: &mut [[f32; 2]],
        now_before_push: std::time::Instant,
        queued_before: usize,
        rate: u32,
        output_latency_ns: u64,
    ) {
        output.fill([0.0; 2]);
        let mut out_idx = 0usize;
        if self.pre_silence_remaining > 0 {
            let take = self.pre_silence_remaining.min(output.len());
            self.pre_silence_remaining -= take;
            out_idx += take;
        }
        if self.pre_silence_remaining == 0
            && self.emit_offset < self.probe.len()
            && out_idx < output.len()
        {
            if self.reference_play_at.is_none() {
                let delay = Duration::from_secs_f64(
                    (queued_before + out_idx) as f64 / f64::from(rate.max(8_000)),
                );
                let play_at = now_before_push + delay;
                self.reference_play_at = Some(play_at);
                self.expected_audible_at = Some(play_at + Duration::from_nanos(output_latency_ns));
            }
            let rem = output.len() - out_idx;
            let probe_rem = self.probe.len() - self.emit_offset;
            let n = rem.min(probe_rem);
            for i in 0..n {
                let s = self.probe[self.emit_offset + i];
                output[out_idx + i] = [s, s];
            }
            self.emit_offset += n;
        }
    }

    fn push_captured(&mut self, frame: [f32; 2], at: std::time::Instant) {
        if self.reference_play_at.is_some() && self.captured.len() < self.max_capture_frames {
            self.captured.push(frame);
            self.captured_instants.push(at);
        }
    }

    fn is_ready_to_finish(&self, now: std::time::Instant, rate: u32) -> bool {
        if now >= self.deadline {
            return true;
        }
        if self.emit_offset < self.probe.len() {
            return false;
        }
        let Some(audible_at) = self.expected_audible_at else {
            return false;
        };
        if self.captured.len() >= self.max_capture_frames {
            return true;
        }
        let probe_dur = Duration::from_secs_f64(
            self.probe.len() as f64 / f64::from(rate.max(8_000)),
        );
        let capture_until = audible_at + Duration::from_millis(620) + probe_dur;
        self.captured_instants
            .last()
            .is_some_and(|&last| last >= capture_until)
    }

    fn finish_in_background(self, events: Sender<EngineEvent>, rate: u32) {
        let (Some(play_at), Some(audible_at)) =
            (self.reference_play_at, self.expected_audible_at)
        else {
            let _ = events.send(EngineEvent::LoopbackMeasured(self.request, Err(
                "Loopback test timed out before the calibration pulse could be played.".into(),
            )));
            return;
        };
        if self.captured.is_empty() {
            let _ = events.send(EngineEvent::LoopbackMeasured(self.request, Err(
                "Timed out waiting for audio input frames during loopback test. Verify your input device is active."
                    .into(),
            )));
            return;
        }
        std::thread::spawn(move || {
            let result = crate::recording_timing::measure_loopback_round_trip(
                &self.captured,
                &self.captured_instants,
                play_at,
                audible_at,
                &self.probe,
                rate,
            );
            let _ = events.send(EngineEvent::LoopbackMeasured(self.request, result));
        });
    }
}

/// The independent WAV writer receives every accepted capture frame. Monitoring
/// buffers complete callback periods and interpolates independent clock drift.
struct InputCapture {
    processor: InputProcessor,
    monitor: MonitorInput,
    wet_monitoring: bool,
    latest_capture_at: Option<std::time::Instant>,
}
impl InputCapture {
    fn new(rate: u32) -> Self {
        Self {
            processor: InputProcessor::new(rate),
            monitor: MonitorInput::new(rate),
            wet_monitoring: false,
            latest_capture_at: None,
        }
    }
    fn drain(
        &mut self,
        input: &mut rtrb::Consumer<CapturedFrame>,
        recording: &mut Option<Recording>,
        shared: &Shared,
        events: &Sender<EngineEvent>,
        rate: u32,
    ) {
        self.drain_with_loopback(input, recording, shared, events, rate, None);
    }

    fn drain_with_loopback(
        &mut self,
        input: &mut rtrb::Consumer<CapturedFrame>,
        recording: &mut Option<Recording>,
        shared: &Shared,
        events: &Sender<EngineEvent>,
        rate: u32,
        mut loopback: Option<&mut LoopbackProbeSession>,
    ) {
        let mut samples = [[0.0; 2]; BLOCK];
        let mut timestamps = [std::time::Instant::now(); BLOCK];
        let input_period = shared.input_engine_period.load(Ordering::Relaxed);
        let output_period = shared.output_engine_period.load(Ordering::Relaxed);
        self.monitor.configure(
            if input_period == 0 {
                shared.input_buffer_frames.load(Ordering::Relaxed)
            } else {
                input_period
            } as usize,
            if output_period == 0 {
                shared.output_buffer_frames.load(Ordering::Relaxed)
            } else {
                output_period
            } as usize,
            rate,
        );
        let channels = shared.input_channels.load(Ordering::Relaxed);
        if channels > 0 {
            self.processor.set_channels(channels);
        }
        let mut peak = 0.0_f32;
        let mut received = false;
        let direct = shared.direct_monitor.load(Ordering::Relaxed);
        let loopback_active = loopback.is_some();
        loop {
            let mut count = 0;
            for (index, frame) in samples.iter_mut().enumerate() {
                let Ok(captured) = input.pop() else {
                    break;
                };
                *frame = captured.samples;
                timestamps[index] = captured.at;
                self.latest_capture_at = Some(
                    self.latest_capture_at
                        .map_or(captured.at, |previous| previous.max(captured.at)),
                );
                count += 1;
            }
            if count == 0 {
                break;
            }
            received = true;
            if let Some(session) = loopback.as_deref_mut() {
                for index in 0..count {
                    peak = peak
                        .max(samples[index][0].abs())
                        .max(samples[index][1].abs());
                    session.push_captured(samples[index], timestamps[index]);
                }
                continue;
            }
            if !direct {
                self.processor.process(&mut samples[..count]);
            }
            for index in 0..count {
                peak = peak
                    .max(samples[index][0].abs())
                    .max(samples[index][1].abs());
                if !direct || self.wet_monitoring {
                    self.monitor.push(CapturedFrame {
                        source_key: 0,
                        samples: samples[index],
                        at: timestamps[index],
                    });
                }
            }
            if let Some(record) = recording {
                let first = timestamps[..count]
                    .iter()
                    .position(|at| record.capture_start.accepts(*at));
                if let Some(first) = first {
                    let mut accepted_chunks = Vec::new();
                    let mut send_failure = None;
                    {
                        let sink = shared.recording_sender.lock().unwrap();
                        if let Some(sink) = sink.as_ref() {
                            let end = sink.cutoff.map_or(count, |cutoff| {
                                timestamps[..count].partition_point(|at| *at <= cutoff)
                            });
                            if end > first {
                                let accepted = end - first;
                                if sink.targets.iter().any(|target| {
                                    target.sender.is_full() || target.failed.load(Ordering::Acquire)
                                }) {
                                    send_failure = Some(accepted);
                                } else {
                                    for target in &sink.targets {
                                        let chunk: Vec<_> = samples[first..end]
                                            .iter()
                                            .map(|frame| target.source.route_raw_samples(*frame))
                                            .collect();
                                        if target.sender.try_send(chunk.clone()).is_err() {
                                            send_failure = Some(accepted);
                                            break;
                                        }
                                        accepted_chunks.push((target.track_id, chunk));
                                    }
                                }
                            }
                        }
                    }
                    if let Some(accepted) = send_failure {
                        shared
                            .input_drops
                            .fetch_add(accepted as u64, Ordering::Relaxed);
                        finish_recording(recording, shared);
                        let _ = events.send(EngineEvent::Message("Recording stopped: a WAV writer could not keep up; all captured sources were finalized".into()));
                    } else if !accepted_chunks.is_empty() {
                        let mut previews = shared.recording_previews.lock().unwrap();
                        for (track_id, chunk) in accepted_chunks {
                            if let Some(preview) = previews
                                .iter_mut()
                                .find(|preview| preview.track_id == track_id)
                            {
                                preview.append(&chunk);
                            }
                        }
                        *shared.recording_preview.lock().unwrap() = previews.first().cloned();
                    }
                }
            }
        }
        if received {
            shared.input_peak.store(peak.to_bits(), Ordering::Relaxed);
        }
        if !loopback_active {
            if !direct || self.wet_monitoring {
                self.monitor.finish_capture();
            }
            if !direct {
                shared
                    .monitor_buffer_frames
                    .store(self.monitor.len() as u32, Ordering::Relaxed);
                shared
                    .monitor_rebuffers
                    .store(self.monitor.rebuffers, Ordering::Relaxed);
                let age = self.monitor.capture_age();
                shared.input_capture_age_ns.store(
                    age.as_nanos().min(u64::MAX as u128) as u64,
                    Ordering::Relaxed,
                );
            }
        }
    }
}

fn playback_queue_periods(backend: AudioBackend, configured: u32) -> Result<usize, String> {
    match configured {
        0 => Ok(if backend == AudioBackend::Asio {
            ASIO_AUTO_PLAYBACK_PERIODS
        } else {
            2
        }),
        1..=4 => Ok(configured as usize),
        _ => Err("Playback buffer must be Auto or between one and four periods".into()),
    }
}

fn output_queue_target(period: usize, capacity: usize, periods: usize) -> usize {
    // The fixed render block is the minimum replenishment quantum when the
    // hardware uses smaller periods. Ring capacity remains the hard bound.
    period
        .max(BLOCK)
        .saturating_mul(periods.max(1))
        .min(capacity)
}

fn output_ring_capacity(period: usize, max_callback: usize, backend: AudioBackend) -> usize {
    let periods = if backend == AudioBackend::Asio {
        ASIO_AUTO_PLAYBACK_PERIODS
    } else {
        4
    };
    // Whole-block pushes must still fit when a hardware callback consumes a
    // non-multiple of BLOCK. In particular, a 480-frame WASAPI period cannot
    // be sustained by the 512-frame ring formerly derived from a 128 request.
    period
        .max(max_callback)
        .max(BLOCK)
        .saturating_mul(periods)
        .div_ceil(BLOCK)
        .saturating_mul(BLOCK)
}

fn finalize_captured_recording(
    cutoff: std::time::Instant,
    capture: &mut InputCapture,
    input: &mut rtrb::Consumer<CapturedFrame>,
    recording: &mut Option<Recording>,
    shared: &Shared,
    events: &Sender<EngineEvent>,
    rate: u32,
) {
    request_recording_stop(shared, cutoff);
    if let Some(record) = recording {
        record.stop_requested_at = Some(
            record
                .stop_requested_at
                .map_or(cutoff, |previous| previous.min(cutoff)),
        );
    }
    capture.drain(input, recording, shared, events, rate);
    finish_stopped_recording(
        capture,
        recording,
        shared,
        events,
        std::time::Instant::now(),
    );
}

/// An input callback can arrive after Stop while containing samples captured
/// before its cutoff. Keep the writer available until the capture clock has
/// reached that cutoff, without blocking the worker or accepting later samples.
fn finish_stopped_recording(
    capture: &InputCapture,
    recording: &mut Option<Recording>,
    shared: &Shared,
    events: &Sender<EngineEvent>,
    now: std::time::Instant,
) {
    let Some(record) = recording.as_ref() else {
        return;
    };
    let Some(cutoff) = record.stop_requested_at else {
        return;
    };
    let disconnected = shared.recording_sender.lock().unwrap().is_none();
    let cancelled_count_in = matches!(record.capture_start, CaptureStart::CountIn(_));
    let captured_through_cutoff = capture.latest_capture_at.is_some_and(|at| at >= cutoff);
    let timed_out = now.saturating_duration_since(cutoff) >= Duration::from_secs(2);
    if disconnected || cancelled_count_in || captured_through_cutoff || timed_out {
        finish_recording(recording, shared);
        if (timed_out || disconnected) && !cancelled_count_in && !captured_through_cutoff {
            let _ = events.send(EngineEvent::Message(
                "Recording finalized before the input stream confirmed the stop boundary; verify the end of the take".into(),
            ));
        }
    }
}

fn write_monitor_matrix(shared: &Shared, matrix: [[f32; 2]; 2]) {
    let _route = shared.monitor_route_write.lock().unwrap();
    shared.monitor_matrix.store(matrix);
    shared.monitor_route_revision.fetch_add(1, Ordering::SeqCst);
}

fn refresh_monitor_matrix(shared: &Shared, revision: &mut u64, matrix: &mut [[f32; 2]; 2]) {
    let latest = shared.monitor_route_revision.load(Ordering::SeqCst);
    if latest != *revision
        && let Some(next) = shared.monitor_matrix.snapshot()
    {
        *matrix = next;
        *revision = latest;
    }
}

fn monitor_matrix_at_frame(
    shared: &Shared,
    mut matrix: [[f32; 2]; 2],
    frame: u64,
) -> [[f32; 2]; 2] {
    for (channel, deadline) in shared.monitor_direct_block_until.iter().enumerate() {
        if frame < deadline.load(Ordering::SeqCst) {
            for row in &mut matrix {
                row[channel] = 0.0;
            }
        }
    }
    matrix
}

fn drain_wet_monitor_tail(shared: &Shared, queued_frames: usize, mask: u8) {
    let boundary = shared
        .output_frames_consumed
        .load(Ordering::SeqCst)
        .saturating_add(queued_frames as u64)
        .saturating_add(u64::from(
            shared
                .output_engine_period
                .load(Ordering::Relaxed)
                .max(shared.output_buffer_frames.load(Ordering::Relaxed)),
        ));
    for (channel, deadline) in shared.monitor_direct_block_until.iter().enumerate() {
        if mask & (1 << channel) != 0 {
            deadline.fetch_max(boundary, Ordering::SeqCst);
        }
    }
}

fn publish_monitor_graph(
    shared: &Shared,
    renderer: &Renderer,
    queued_frames: usize,
    revision: u64,
) -> bool {
    let _route = shared.monitor_route_write.lock().unwrap();
    if revision != shared.monitor_revision.load(Ordering::SeqCst) {
        return false;
    }
    let wet = direct_monitoring::needs_wet_input(&renderer.effective_project);
    let mask = if wet {
        direct_monitoring::worker_source_mask(&renderer.effective_project)
    } else {
        0
    };
    let previous = shared.worker_monitor_mask.load(Ordering::SeqCst) as u8;
    if previous & !mask != 0 {
        // Old wet frames already queued must be heard once. Enable their new
        // dry route only after those frames and the in-flight callback drain.
        drain_wet_monitor_tail(shared, queued_frames, previous & !mask);
    }
    shared
        .worker_monitor_mask
        .store(mask as u32, Ordering::SeqCst);
    let matrix = direct_monitoring::matrix(&renderer.effective_project, legacy_source(shared));
    shared.monitor_matrix.store(matrix);
    shared.monitor_route_revision.fetch_add(1, Ordering::SeqCst);
    shared.monitor_direct_active.store(
        matrix.iter().flatten().any(|gain| *gain != 0.0),
        Ordering::Relaxed,
    );
    shared.wet_monitoring.store(wet, Ordering::Relaxed);
    *shared.recording_mode.lock().unwrap() = renderer.recording_mode.clone();
    true
}

fn render_worker(
    commands: Receiver<Command>,
    events: Sender<EngineEvent>,
    shared: Arc<Shared>,
    producer: &mut rtrb::Producer<[f32; 2]>,
    mut input: rtrb::Consumer<CapturedFrame>,
    rate: u32,
) {
    let _ = shared.render_thread.set(thread::current());
    let _priority = render_priority::RenderPriority::register();
    let mut renderer = Renderer::new(Project::new(), Path::new("."), rate).expect("empty project");
    renderer.live_inputs_active = true;
    let mut chord_map_preview: Option<Box<chord_map_audition::ChordPreview>> = None;
    let mut native_preview: Option<Box<native_audition::NativePreview>> = None;
    let mut sample_preview: Option<(Uuid, crate::reference_audition::SampleAudition)> = None;
    let mut recording: Option<Recording> = None;
    let mut output = [[0.0; 2]; BLOCK];
    let mut captured = [[0.0; 2]; BLOCK];
    let mut capture = InputCapture::new(rate);
    let mut pending_snapshots = std::collections::VecDeque::<(SnapshotScope, std::time::Instant)>::new();
    let mut snapshots: Vec<StateSnapshot> = Vec::new();
    let mut parameter_queries: Vec<ControllerQuery<Vec<ParameterInfo>>> = Vec::new();
    let mut effect_controls = effect_control::EffectControl::default();
    let mut state_barriers = Vec::new();
    let mut count_in_anchor = None;
    let mut preview_finish: Option<(Uuid, std::time::Instant)> = None;
    let mut editor_states = HashMap::new();
    let mut last_editor_poll = std::time::Instant::now();
    let mut shutdown_requested = false;
    let mut live_project_revision = 0;
    #[cfg(test)]
    let mut written_frames = 0_u64;
    let mut loopback_probe: Option<LoopbackProbeSession> = None;
    let supersedes_loopback = |command: &Command| {
        matches!(
            command,
            Command::Play
                | Command::CountIn(..)
                | Command::CountInRecordMany { .. }
                | Command::RecordMany(..)
                | Command::Preview { .. }
                | Command::NativePreview(..)
                | Command::SamplePreview { .. }
                | Command::ChordMapPreview(..)
                | Command::Shutdown
        )
    };
    while shared.running.load(Ordering::Relaxed) {
        if preview_finish.is_some_and(|(_, at)| std::time::Instant::now() >= at) {
            let (request, _) = preview_finish.take().unwrap();
            shared.playing.store(false, Ordering::Relaxed);
            if sample_preview.as_ref().is_some_and(|(active, _)| *active == request) {
                sample_preview = None;
            }
            let send = native_preview
                .as_mut()
                .filter(|preview| preview.request == request)
                .is_none_or(|preview| preview.complete_once().is_some());
            if send {
                let _ = events.send(EngineEvent::PreviewFinished { request });
            }
        }
        for command in commands.try_iter().take(COMMANDS_PER_RENDER_TURN) {
            let command = match command {
                #[cfg(test)]
                Command::CountInRecord {
                    request,
                    beats,
                    track,
                    path,
                    start,
                } => Command::CountInRecordMany {
                    request,
                    beats,
                    start,
                    targets: vec![AudioRecordTarget {
                        track_id: track,
                        path,
                        input_source: renderer
                            .project
                            .find_track(track)
                            .and_then(|track| track.audio_input)
                            .unwrap_or(legacy_source(&shared)),
                    }],
                },
                #[cfg(test)]
                Command::Record(track, path, start) => Command::RecordMany(
                    vec![AudioRecordTarget {
                        track_id: track,
                        path,
                        input_source: renderer
                            .project
                            .find_track(track)
                            .and_then(|track| track.audio_input)
                            .unwrap_or(legacy_source(&shared)),
                    }],
                    start,
                ),
                other => other,
            };
            if supersedes_loopback(&command)
                && let Some(session) = loopback_probe.take()
            {
                let _ = events.send(EngineEvent::LoopbackMeasured(session.request, Err(
                    "Loopback latency test aborted.".into(),
                )));
            }
            if (native_preview.is_some() || sample_preview.is_some())
                && native_audition::supersedes(&command)
            {
                if let Some(mut preview) = native_preview.take() {
                    preview.silence();
                    if let Some(request) = preview.complete_once() {
                        let _ = events.send(EngineEvent::PreviewFinished { request });
                    }
                }
                if let Some((request, _)) = sample_preview.take() {
                    let _ = events.send(EngineEvent::PreviewFinished { request });
                }
                preview_finish = None;
                shared.playing.store(renderer.playing, Ordering::Relaxed);
                capture.wet_monitoring =
                    direct_monitoring::needs_wet_input(&renderer.effective_project);
                capture.monitor.reset_routing();
                publish_monitor_graph(
                    &shared,
                    &renderer,
                    producer.buffer().capacity() - producer.slots(),
                    live_project_revision,
                );
            }
            match command {
                Command::Effect(command) => effect_controls.handle(command, &mut renderer, &events),
                #[cfg(feature = "ui-screenshot")]
                Command::StallForValidation(duration) => thread::sleep(duration),
                Command::Project(project, path, revision) => {
                    if revision != shared.monitor_revision.load(Ordering::SeqCst) {
                        continue;
                    }
                    if let Some(preview) = &mut chord_map_preview {
                        preview.stop();
                    }
                    preview_finish = None;
                    if renderer.preview.is_some() {
                        renderer.stop();
                    }
                    renderer.recording_mode_allowed = true;
                    renderer.auto_low_latency_recording =
                        shared.auto_low_latency_recording.load(Ordering::Relaxed);
                    if let Err(e) = renderer.set_project(project, &path) {
                        let _ = events.send(EngineEvent::Message(e));
                    }
                    live_project_revision = revision;
                    let wet_monitoring =
                        direct_monitoring::needs_wet_input(&renderer.effective_project);
                    if capture.wet_monitoring != wet_monitoring {
                        capture.monitor.reset_routing();
                    }
                    capture.wet_monitoring = wet_monitoring;
                    if revision == shared.monitor_revision.load(Ordering::SeqCst) {
                        publish_monitor_graph(
                            &shared,
                            &renderer,
                            producer.buffer().capacity() - producer.slots(),
                            revision,
                        );
                    }
                    // The UI publishes current dry-monitor gains immediately.
                    // A slow project/plugin load must never restore stale gains.
                    for track in &renderer.tracks {
                        if let Some(plugin) = &track.plugin
                            && let Some(reference) = &track.track.plugin
                        {
                            let _ = events.send(EngineEvent::InstrumentReady {
                                track_id: track.track.id,
                                path: reference.path.clone(),
                                class_id: reference.class_id.clone(),
                                outputs: plugin.output_ports(),
                            });
                        }
                    }
                }
                Command::RetryFailedInstrument(track_id) => {
                    renderer.retry_failed_instrument(track_id);
                }
                Command::ChordMapPreview(mut preview) => {
                    if recording.is_some()
                        || renderer.count_in.is_some()
                        || !renderer.midi_recording_tracks.is_empty()
                    {
                        let _ = events.send(EngineEvent::Message(
                            "Finish recording before auditioning chord inspiration".into(),
                        ));
                        continue;
                    }
                    if let Some(previous) = chord_map_preview.take() {
                        preview.replace_previous(*previous);
                    }
                    chord_map_preview = Some(preview);
                }
                Command::StopChordMapPreview => {
                    if let Some(preview) = &mut chord_map_preview {
                        preview.stop();
                    }
                }
                Command::NativePreview(preview) => {
                    if recording.is_some()
                        || renderer.count_in.is_some()
                        || !renderer.midi_recording_tracks.is_empty()
                        || renderer.playing
                        || preview.renderer.rate != rate
                    {
                        let _ = events.send(EngineEvent::Message("Pause playback and finish recording before auditioning native accompaniment".into()));
                        let _ = events.send(EngineEvent::PreviewFinished {
                            request: preview.request,
                        });
                        publish_monitor_graph(
                            &shared,
                            &renderer,
                            producer.buffer().capacity() - producer.slots(),
                            live_project_revision,
                        );
                        continue;
                    }
                    if let Some(preview) = &mut chord_map_preview {
                        preview.panic();
                    }
                    preview_finish = None;
                    let previous_mask = shared.worker_monitor_mask.load(Ordering::SeqCst) as u8;
                    if previous_mask != 0 {
                        drain_wet_monitor_tail(
                            &shared,
                            producer.buffer().capacity() - producer.slots(),
                            previous_mask,
                        );
                    }
                    write_monitor_matrix(&shared, [[0.0; 2]; 2]);
                    shared.monitor_direct_active.store(false, Ordering::Relaxed);
                    shared.worker_monitor_mask.store(0, Ordering::SeqCst);
                    shared.wet_monitoring.store(false, Ordering::Relaxed);
                    shared
                        .monitor_effect_latency_frames
                        .store(0, Ordering::Relaxed);
                    capture.wet_monitoring = false;
                    capture.monitor.reset_routing();
                    count_in_anchor = Some(preview.renderer.position);
                    native_preview = Some(preview);
                    shared.playing.store(true, Ordering::Relaxed);
                }
                Command::StopNativePreview => {}
                Command::SamplePreview { request, audio } => {
                    if recording.is_some()
                        || renderer.count_in.is_some()
                        || !renderer.midi_recording_tracks.is_empty()
                        || renderer.playing
                    {
                        let _ = events.send(EngineEvent::Message(
                            "Pause playback and finish recording before previewing audio".into(),
                        ));
                        let _ = events.send(EngineEvent::PreviewFinished { request });
                        publish_monitor_graph(
                            &shared,
                            &renderer,
                            producer.buffer().capacity() - producer.slots(),
                            live_project_revision,
                        );
                        continue;
                    }
                    if let Some(preview) = &mut chord_map_preview {
                        preview.panic();
                    }
                    preview_finish = None;
                    let previous_mask = shared.worker_monitor_mask.load(Ordering::SeqCst) as u8;
                    if previous_mask != 0 {
                        drain_wet_monitor_tail(
                            &shared,
                            producer.buffer().capacity() - producer.slots(),
                            previous_mask,
                        );
                    }
                    write_monitor_matrix(&shared, [[0.0; 2]; 2]);
                    shared.monitor_direct_active.store(false, Ordering::Relaxed);
                    shared.worker_monitor_mask.store(0, Ordering::SeqCst);
                    capture.wet_monitoring = false;
                    capture.monitor.reset_routing();
                    sample_preview = Some((request, audio));
                    shared.playing.store(true, Ordering::Relaxed);
                }
                Command::ReferenceSide(request, side) => {
                    if let Some((active, audio)) = &mut sample_preview
                        && *active == request
                    {
                        audio.select(side);
                    }
                }
                #[cfg(test)]
                Command::ProbeNativePreview(done) => {
                    let _ = done.send(native_audition::OriginalSnapshot::capture(&renderer));
                }
                Command::Preview {
                    request,
                    project,
                    directory,
                    start,
                    end,
                } => {
                    preview_finish = None;
                    if recording.is_some() || renderer.count_in.is_some() {
                        let _ = events.send(EngineEvent::Message(
                            "End the current take before auditioning an idea".into(),
                        ));
                        let _ = events.send(EngineEvent::PreviewFinished { request });
                        continue;
                    }
                    renderer.recording_mode_allowed = false;
                    let result = if recording.is_some() || renderer.count_in.is_some() {
                        Err("End the current take before auditioning an idea".into())
                    } else {
                        renderer
                            .set_project(project, &directory)
                            .and_then(|()| renderer.start_preview(request, start, end))
                    };
                    capture.wet_monitoring = false;
                    let previous_mask = shared.worker_monitor_mask.load(Ordering::SeqCst) as u8;
                    if previous_mask != 0 {
                        drain_wet_monitor_tail(
                            &shared,
                            producer.buffer().capacity() - producer.slots(),
                            previous_mask,
                        );
                    }
                    *shared.recording_mode.lock().unwrap() = Default::default();
                    shared.worker_monitor_mask.store(0, Ordering::SeqCst);
                    shared.wet_monitoring.store(false, Ordering::Relaxed);
                    shared
                        .monitor_effect_latency_frames
                        .store(0, Ordering::Relaxed);
                    capture.monitor.reset_routing();
                    count_in_anchor = Some(start);
                    shared.playing.store(result.is_ok(), Ordering::Relaxed);
                    if let Err(error) = result {
                        renderer.stop();
                        let _ = events.send(EngineEvent::Message(error));
                        let _ = events.send(EngineEvent::PreviewFinished { request });
                    }
                }
                Command::Play => {
                    preview_finish = None;
                    renderer.play();
                    count_in_anchor = Some(renderer.position);
                    shared
                        .count_in_beats_remaining
                        .store(0.0_f64.to_bits(), Ordering::Relaxed);
                    shared.playing.store(true, Ordering::Relaxed);
                }
                Command::CountIn(request, beats) => match renderer.start_count_in(request, beats) {
                    Ok(()) => {
                        count_in_anchor = Some(renderer.position);
                        shared.playing.store(false, Ordering::Relaxed);
                        shared
                            .count_in_beats_remaining
                            .store(beats.to_bits(), Ordering::Relaxed);
                    }
                    Err(error) => {
                        let _ = events.send(EngineEvent::CountInFailed { request, error });
                    }
                },
                Command::CountInRecordMany {
                    request,
                    beats,
                    targets,
                    start,
                } => {
                    if let Some(preview) = &mut chord_map_preview {
                        preview.panic();
                    }
                    let result = if recording.is_some() {
                        Err("Already recording".into())
                    } else {
                        start_recording_writers(
                            targets,
                            start,
                            rate,
                            CaptureStart::CountIn(request),
                            &shared,
                            &events,
                        )
                    };
                    match result {
                        Ok(prepared) => {
                            recording = Some(prepared);
                            shared.recording.store(true, Ordering::Relaxed);
                            match renderer.start_count_in(request, beats) {
                                Ok(()) => {
                                    count_in_anchor = Some(start);
                                    shared.playing.store(false, Ordering::Relaxed);
                                    shared
                                        .count_in_beats_remaining
                                        .store(beats.to_bits(), Ordering::Relaxed);
                                }
                                Err(error) => {
                                    finish_recording(&mut recording, &shared);
                                    let _ =
                                        events.send(EngineEvent::CountInFailed { request, error });
                                }
                            }
                        }
                        Err(error) => {
                            let _ = events.send(EngineEvent::CountInFailed { request, error });
                        }
                    }
                }
                Command::InputProcessing(settings) => {
                    if capture.processor.set_settings(settings) {
                        capture.monitor.reset_routing();
                    }
                    shared.input_channel_available.store(
                        settings
                            .channel
                            .is_available(shared.input_channels.load(Ordering::Relaxed)),
                        Ordering::Relaxed,
                    );
                }
                Command::Pause(beat) => {
                    preview_finish = None;
                    renderer.pause();
                    renderer.position = beat;
                    count_in_anchor = None;
                    shared
                        .count_in_beats_remaining
                        .store(0.0_f64.to_bits(), Ordering::Relaxed);
                    shared.playing.store(false, Ordering::Relaxed);
                    finalize_captured_recording(
                        std::time::Instant::now(),
                        &mut capture,
                        &mut input,
                        &mut recording,
                        &shared,
                        &events,
                        rate,
                    );
                }
                Command::Stop => {
                    if let Some(preview) = &mut chord_map_preview {
                        preview.stop();
                    }
                    preview_finish = None;
                    renderer.stop();
                    count_in_anchor = None;
                    shared
                        .count_in_beats_remaining
                        .store(0.0_f64.to_bits(), Ordering::Relaxed);
                    shared.playing.store(false, Ordering::Relaxed);
                    finalize_captured_recording(
                        std::time::Instant::now(),
                        &mut capture,
                        &mut input,
                        &mut recording,
                        &shared,
                        &events,
                        rate,
                    );
                }
                Command::Seek(beat) => {
                    preview_finish = None;
                    renderer.seek(beat);
                    count_in_anchor = Some(renderer.position);
                    shared
                        .count_in_beats_remaining
                        .store(0.0_f64.to_bits(), Ordering::Relaxed);
                    shared
                        .position
                        .store(renderer.position.to_bits(), Ordering::Relaxed);
                }
                Command::MidiRecordingTracks(tracks) => {
                    renderer.set_midi_recording_tracks(tracks);
                    if !renderer.midi_recording_tracks.is_empty()
                        && let Some(preview) = &mut chord_map_preview
                    {
                        preview.panic();
                    }
                }
                Command::Panic => {
                    renderer.panic();
                    if let Some(preview) = &mut chord_map_preview {
                        preview.panic();
                    }
                    shared.chord_map_preview_index.store(0, Ordering::Relaxed);
                }
                Command::AuditionNote(id, note, velocity) => {
                    renderer.route_live_note(id, note, velocity, true, true);
                }
                Command::Note(id, note, velocity, on) => {
                    renderer.queue_live_note(id, note, velocity, on);
                }
                Command::Controller(id, controller, value) => {
                    renderer.control_change(id, controller, value);
                }
                Command::Bend(id, value) => {
                    renderer.pitch_bend(id, value);
                }
                Command::Metronome(on) => renderer.metronome = on,
                Command::OpenEditor(id) => {
                    if let Some(plugin) = renderer
                        .tracks
                        .iter_mut()
                        .find(|t| t.track.id == id)
                        .and_then(|t| t.plugin.as_mut())
                    {
                        match plugin.request_editor(true) {
                            Ok(()) =>
                            {
                                #[cfg(feature = "ui-screenshot")]
                                if std::env::var_os("DAW_TEST_CLOSE").is_some() {
                                    eprintln!("Close probe: native editor opened for {id}");
                                }
                            }
                            Err(e) => {
                                let _ = events.send(EngineEvent::Message(e));
                            }
                        }
                    }
                }
                Command::CloseEditor(id) => {
                    if let Some(plugin) = renderer
                        .tracks
                        .iter_mut()
                        .find(|t| t.track.id == id)
                        .and_then(|t| t.plugin.as_mut())
                    {
                        let _ = plugin.request_editor(false);
                    }
                }
                Command::Parameter(id, param, value) => {
                    if let Some(plugin) = renderer
                        .tracks
                        .iter_mut()
                        .find(|t| t.track.id == id)
                        .and_then(|t| t.plugin.as_mut())
                        && let Err(e) = plugin.set_parameter(param, value)
                    {
                        let _ = events.send(EngineEvent::Message(e));
                    }
                }
                Command::GetParameters(id) => {
                    if parameter_queries.iter().any(|query| query.track_id == id) {
                        continue;
                    }
                    if let Some(plugin) = renderer
                        .tracks
                        .iter()
                        .find(|t| t.track.id == id)
                        .and_then(|t| t.plugin.as_ref())
                    {
                        match plugin.request_parameters() {
                            Ok(result) => {
                                let reference = renderer
                                    .tracks
                                    .iter()
                                    .find(|track| track.track.id == id)
                                    .and_then(|track| track.track.plugin.clone())
                                    .expect("Loaded instrument reference");
                                parameter_queries.push(ControllerQuery {
                                    track_id: id,
                                    instance_id: plugin.instance_id(),
                                    reference,
                                    result,
                                    started: std::time::Instant::now(),
                                });
                            }
                            Err(e) => {
                                let _ = events.send(EngineEvent::Message(e));
                            }
                        }
                    }
                }
                Command::GetState => {
                    // Apply queued controller changes to DSP before asking for its state.
                    pending_snapshots.push_back((SnapshotScope::Project, std::time::Instant::now()));
                }
                Command::GetEffectState(track) => pending_snapshots.push_back((SnapshotScope::TrackEffects(track), std::time::Instant::now())),
                Command::GetInstrumentState(track) => pending_snapshots.push_back((SnapshotScope::Instrument(track), std::time::Instant::now())),
                Command::RecordMany(targets, start) => {
                    if let Some(preview) = &mut chord_map_preview {
                        preview.panic();
                    }
                    if recording.is_some() {
                        continue;
                    }
                    while input.pop().is_ok() {}
                    let failed_tracks: Vec<_> =
                        targets.iter().map(|target| target.track_id).collect();
                    match start_recording_writers(
                        targets,
                        start,
                        rate,
                        CaptureStart::Immediate,
                        &shared,
                        &events,
                    ) {
                        Ok(prepared) => {
                            recording = Some(prepared);
                            renderer.play();
                            shared.recording.store(true, Ordering::Relaxed);
                            shared.playing.store(true, Ordering::Relaxed);
                        }
                        Err(error) => {
                            for track_id in failed_tracks {
                                let _ = events.send(EngineEvent::RecordingFailed {
                                    track_id,
                                    error: error.clone(),
                                });
                            }
                        }
                    }
                }
                #[cfg(test)]
                Command::CountInRecord { .. } | Command::Record(..) => {
                    unreachable!("Normalized recording command")
                }
                Command::StopRecord(cutoff) => {
                    finalize_captured_recording(
                        cutoff,
                        &mut capture,
                        &mut input,
                        &mut recording,
                        &shared,
                        &events,
                        rate,
                    );
                }
                Command::StartLoopbackTest(request) => {
                    if loopback_probe.is_some() {
                        let _ = events.send(EngineEvent::LoopbackMeasured(request, Err("Another loopback test is active.".into())));
                        continue;
                    }
                    if recording.is_some()
                        || renderer.playing
                        || renderer.count_in.is_some()
                        || native_preview.is_some()
                        || sample_preview.is_some()
                    {
                        let _ = events.send(EngineEvent::LoopbackMeasured(request, Err(
                            "Stop transport and recording before running the loopback test.".into(),
                        )));
                        continue;
                    }
                    if let Some(preview) = &mut chord_map_preview {
                        preview.panic();
                    }
                    while input.pop().is_ok() {}
                    loopback_probe = Some(LoopbackProbeSession::new(request, rate));
                }
                Command::CancelLoopbackTest(request) => {
                    if loopback_probe.as_ref().is_some_and(|probe| probe.request == request) {
                        loopback_probe = None;
                        let _ = events.send(EngineEvent::LoopbackMeasured(request, Err(
                            "Loopback latency test cancelled.".into(),
                        )));
                    }
                }
                Command::Barrier(done) => {
                    if !pending_snapshots.is_empty()
                        || !snapshots.is_empty()
                        || recording
                            .as_ref()
                            .is_some_and(|record| record.stop_requested_at.is_some())
                    {
                        state_barriers.push(done);
                    } else {
                        let _ = done.send(());
                    }
                }
                Command::Shutdown => {
                    if let Some(preview) = &mut chord_map_preview {
                        preview.panic();
                    }
                    shutdown_requested = true;
                    renderer.cancel_instrument_startups();
                    renderer.stop();
                    finalize_captured_recording(
                        std::time::Instant::now(),
                        &mut capture,
                        &mut input,
                        &mut recording,
                        &shared,
                        &events,
                        rate,
                    );
                }
            }
        }
        shared.chord_map_preview_index.store(
            chord_map_preview
                .as_ref()
                .and_then(|preview| preview.active_index())
                .map_or(0, |index| index as u32 + 1),
            Ordering::Relaxed,
        );
        if let Some(preview) = &native_preview {
            preview.renderer.publish_channel_meters(&shared);
        } else {
            renderer.publish_channel_meters(&shared);
        }
        if live_project_revision == shared.monitor_revision.load(Ordering::SeqCst) {
            renderer.poll_instrument_startups();
            renderer.poll_effects();
        }
        effect_controls.poll(&mut renderer, &events);
        for event in renderer.instrument_events.drain(..) {
            let _ = events.send(event);
        }
        if last_editor_poll.elapsed() >= std::time::Duration::from_millis(100) {
            for track in &renderer.tracks {
                let open = track
                    .plugin
                    .as_ref()
                    .is_some_and(PluginInstrument::editor_is_open);
                if editor_states.insert(track.track.id, open) != Some(open) {
                    let _ = events.send(EngineEvent::EditorState {
                        track_id: track.track.id,
                        open,
                    });
                }
            }
            editor_states.retain(|id, _| renderer.tracks.iter().any(|t| t.track.id == *id));
            last_editor_poll = std::time::Instant::now();
        }
        // Native editor painting and controller queries run elsewhere. Only
        // completed owned data crosses back, so the worker keeps replenishing
        // its output ring while periodic parameter/state polling is pending.
        parameter_queries.retain(|query| {
            let Some(result) = poll_controller_query(query) else {
                return true;
            };
            let current = renderer
                .tracks
                .iter()
                .find(|track| track.track.id == query.track_id)
                .and_then(|track| track.plugin.as_ref());
            if current.is_some_and(|current| current.instance_id() == query.instance_id) {
                match result {
                    Ok(values) => {
                        let _ = events.send(EngineEvent::Parameters {
                            track_id: query.track_id,
                            values,
                        });
                    }
                    Err(error) => {
                        let _ = events.send(EngineEvent::Message(error));
                    }
                }
            }
            false
        });
        if snapshots.is_empty()
            && let Some(&(scope, queued)) = pending_snapshots.front()
            && (queued.elapsed() >= std::time::Duration::from_secs(10) || !match scope {
                SnapshotScope::Project => renderer.snapshot_waits_for_effects(None),
                SnapshotScope::TrackEffects(track) => renderer.snapshot_waits_for_effects(Some(track)),
                SnapshotScope::Instrument(_) => false,
            })
        {
            pending_snapshots.pop_front();
            // A stopped/reset device may leave the backing ring full forever.
            // Flush VST parameters with zero samples instead of discarding a
            // rendered block or advancing the transport/count-in to save state.
            let mut snapshot = StateSnapshot {
                queries: Vec::new(),
                failures: Vec::new(),
                effects: effect_control::EffectSnapshot::default(),
            };
            for track in renderer.tracks.iter_mut().filter(|track| match scope {
                SnapshotScope::Project => true,
                SnapshotScope::Instrument(id) => track.track.id == id,
                SnapshotScope::TrackEffects(_) => false,
            }) {
                if let Some(plugin) = &mut track.plugin {
                    // Retain the last saved plugin reference if its worker has exited.
                    if plugin.unavailable() {continue;}
                    if let Err(error) = plugin.flush_pending_parameters() {
                        snapshot
                            .failures
                            .push(format!("{}: {error}", track.track.name));
                        continue;
                    }
                    match plugin.request_state() {
                        Ok(result) => {
                            let reference = track
                                .track
                                .plugin
                                .clone()
                                .expect("Loaded instrument reference");
                            snapshot.queries.push(ControllerQuery {
                                track_id: track.track.id,
                                instance_id: plugin.instance_id(),
                                reference,
                                result,
                                started: std::time::Instant::now(),
                            });
                        }
                        Err(error) => snapshot
                            .failures
                            .push(format!("{}: {error}", track.track.name)),
                    }
                }
            }
            if !matches!(scope, SnapshotScope::Instrument(_)) {
                let node = match scope {
                    SnapshotScope::TrackEffects(track) => Some(MixerNode::Track(track)),
                    _ => None,
                };
                snapshot.effects = effect_control::EffectSnapshot::begin(&mut renderer, &mut snapshot.failures, node);
            }
            snapshots.push(snapshot);
        }
        snapshots.retain_mut(|snapshot| {
            snapshot.queries.retain(|query| {
                let Some(result) = poll_controller_query(query) else {
                    return true;
                };
                match result {
                    Ok(state) => {
                        let track = renderer
                            .tracks
                            .iter_mut()
                            .find(|track| track.track.id == query.track_id);
                        let track = track.filter(|track| {
                            track
                                .plugin
                                .as_ref()
                                .is_some_and(|plugin| plugin.instance_id() == query.instance_id)
                        });
                        if let Some(reference) = track.and_then(|track| track.track.plugin.as_mut())
                            && reference.path == query.reference.path
                            && reference.class_id == query.reference.class_id
                            && reference.state == query.reference.state
                            && reference.parameters == query.reference.parameters
                        {
                            reference.state = state.clone();
                            reference.parameters.clear();
                            let _ = events.send(EngineEvent::PluginState {
                                track_id: query.track_id,
                                reference: query.reference.clone(),
                                state,
                            });
                        } else {
                            snapshot.failures.push(
                                "Instrument changed while its state was being captured; retry save"
                                    .into(),
                            );
                        }
                    }
                    Err(error) => snapshot.failures.push(error),
                }
                false
            });
            let effects_done =
                snapshot
                    .effects
                    .poll(&mut renderer, &events, &mut snapshot.failures);
            if !snapshot.queries.is_empty() || !effects_done {
                return true;
            }
            let result = if snapshot.failures.is_empty() {
                Ok(())
            } else {
                Err(snapshot.failures.join("\n"))
            };
            let _ = events.send(EngineEvent::StateSnapshotComplete(result));
            false
        });
        if pending_snapshots.is_empty()
            && snapshots.is_empty()
            && !recording
                .as_ref()
                .is_some_and(|record| record.stop_requested_at.is_some())
        {
            for done in state_barriers.drain(..) {
                let _ = done.send(());
            }
        }
        for track in &mut renderer.tracks {
            if let Some(plugin) = &mut track.plugin
                && let Err(e) = plugin.service_editor()
            {
                let _ = plugin.request_editor(false);
                let _ = events.send(EngineEvent::Message(e));
            }
        }
        if recording
            .as_ref()
            .is_some_and(|r| shared.input_drops.load(Ordering::Relaxed) > r.initial_drops)
        {
            fail_worker_count_in(
                &mut renderer,
                &mut recording,
                &shared,
                &events,
                "Recording stopped during count-in after an input overrun.",
            );
            finish_recording(&mut recording, &shared);
            let _=events.send(EngineEvent::Message("Recording finalized after an input overrun; take has not been silently time-compressed".into()));
        }
        // Capturing and writing do not wait for an output render block. This
        // preserves the input clock and prevents stale microphone monitoring.
        #[cfg(test)]
        let capture_started = std::time::Instant::now();
        capture.drain_with_loopback(
            &mut input,
            &mut recording,
            &shared,
            &events,
            rate,
            loopback_probe.as_mut(),
        );
        if loopback_probe
            .as_ref()
            .is_some_and(|session| session.is_ready_to_finish(std::time::Instant::now(), rate))
            && let Some(session) = loopback_probe.take()
        {
            session.finish_in_background(events.clone(), rate);
        }
        #[cfg(test)]
        {
            let elapsed = capture_started.elapsed().as_nanos().min(u64::MAX as u128) as u64;
            shared
                .test_capture_max_ns
                .fetch_max(elapsed, Ordering::Relaxed);
            shared
                .test_capture_total_ns
                .fetch_add(elapsed, Ordering::Relaxed);
            shared.test_capture_calls.fetch_add(1, Ordering::Relaxed);
        }
        finish_stopped_recording(
            &capture,
            &mut recording,
            &shared,
            &events,
            std::time::Instant::now(),
        );
        if pending_snapshots.is_empty()
            && snapshots.is_empty()
            && !recording
                .as_ref()
                .is_some_and(|record| record.stop_requested_at.is_some())
        {
            for done in state_barriers.drain(..) {
                let _ = done.send(());
            }
        }
        if shutdown_requested {
            if recording.is_none() {
                shared.running.store(false, Ordering::Relaxed);
            } else {
                // Shutdown continues servicing capture without entering a
                // plug-in processing call while its final callback is pending.
                thread::park_timeout(Duration::from_millis(2));
            }
            continue;
        }
        shared.backing_expected.store(
            renderer.playing
                || native_preview
                    .as_ref()
                    .is_some_and(|preview| preview.active())
                || renderer.count_in.is_some()
                || chord_map_preview
                    .as_ref()
                    .is_some_and(|preview| preview.is_active())
                || renderer.tracks.iter().any(|track| track.plugin.is_some())
                || capture.wet_monitoring
                || loopback_probe.is_some(),
            Ordering::Relaxed,
        );
        let queued = producer.buffer().capacity() - producer.slots();
        let period = shared.output_engine_period.load(Ordering::Relaxed) as usize;
        let target = if period > 0 {
            // Backing audio needs scheduling headroom on the worker. Dry
            // monitoring joins the output callback directly and bypasses this queue.
            let configured = shared.output_buffer_periods.load(Ordering::Relaxed) as usize;
            let periods = if configured > 0 {
                configured
            } else if shared.asio_clock.load(Ordering::Relaxed) {
                ASIO_AUTO_PLAYBACK_PERIODS
            } else {
                2
            };
            let callback = shared.output_max_callback_frames.load(Ordering::Relaxed) as usize;
            output_queue_target(period.max(callback), producer.buffer().capacity(), periods)
        } else {
            let initial = shared.output_target_frames.load(Ordering::Relaxed) as usize;
            if initial > 0 {
                initial
            } else {
                producer.buffer().capacity()
            }
        };
        shared
            .output_target_frames
            .store(target as u32, Ordering::Relaxed);
        if queued >= target || producer.slots() < BLOCK {
            thread::park_timeout(Duration::from_millis(5));
            continue;
        }
        renderer.direct_monitoring = shared.direct_monitor.load(Ordering::Relaxed);
        if loopback_probe.is_some()
            || native_preview.is_some()
            || live_project_revision != shared.monitor_revision.load(Ordering::SeqCst)
            || (renderer.direct_monitoring && !capture.wet_monitoring)
        {
            captured.fill([0.0; 2]);
        } else {
            capture.monitor.render(&mut captured, rate);
            shared
                .wet_monitor_buffer_frames
                .store(capture.monitor.len() as u32, Ordering::Relaxed);
            shared
                .wet_monitor_rebuffers
                .store(capture.monitor.rebuffers, Ordering::Relaxed);
            shared.wet_monitor_capture_age_ns.store(
                capture
                    .monitor
                    .capture_age()
                    .as_nanos()
                    .min(u64::MAX as u128) as u64,
                Ordering::Relaxed,
            );
        }
        let preview_request = native_preview
            .as_ref()
            .map(|preview| preview.request)
            .or_else(|| {
                renderer
                    .preview
                    .map(|(request, _)| request)
                    .or_else(|| renderer.preview_drain.map(|(request, _)| request))
            });
        #[cfg(test)]
        let render_started = std::time::Instant::now();
        let mut sample_complete = None;
        let processing_result = if loopback_probe.is_some() {
            output.fill([0.0; 2]);
            Ok(())
        } else if let Some((request, audio)) = &mut sample_preview {
            if audio.render(&mut output) {
                sample_complete = Some(*request);
            }
            Ok(())
        } else if let Some(preview) = &mut native_preview {
            preview.renderer.render(&[], &mut output)
        } else {
            renderer.render(&captured, &mut output)
        };
        #[cfg(test)]
        {
            let elapsed = render_started.elapsed().as_nanos().min(u64::MAX as u128) as u64;
            shared
                .test_render_max_ns
                .fetch_max(elapsed, Ordering::Relaxed);
            shared
                .test_render_total_ns
                .fetch_add(elapsed, Ordering::Relaxed);
            shared.test_render_calls.fetch_add(1, Ordering::Relaxed);
            if elapsed > output.len() as u64 * 1_000_000_000 / u64::from(rate) {
                shared
                    .test_render_late_calls
                    .fetch_add(1, Ordering::Relaxed);
            }
        }
        shared.monitor_effect_latency_frames.store(
            if capture.wet_monitoring {
                renderer.max_latency as u32
            } else {
                0
            },
            Ordering::Relaxed,
        );
        if let Err(e) = &processing_result {
            output.fill([0.0; 2]);
            let finished_request = if let Some(preview) = &mut native_preview {
                preview.silence();
                preview.complete_once()
            } else {
                fail_worker_count_in(
                    &mut renderer,
                    &mut recording,
                    &shared,
                    &events,
                    &format!("Count-in processing stopped: {e}"),
                );
                renderer.stop();
                finish_recording(&mut recording, &shared);
                preview_request
            };
            shared.playing.store(false, Ordering::Relaxed);
            let _ = events.send(EngineEvent::Message(format!("Processing stopped: {e}")));
            if let Some(request) = finished_request {
                let _ = events.send(EngineEvent::PreviewFinished { request });
            }
        }
        if loopback_probe.is_some()
            || recording.is_some()
            || renderer.count_in.is_some()
            || !renderer.midi_recording_tracks.is_empty()
        {
            if let Some(preview) = &mut chord_map_preview {
                preview.panic();
            }
        } else if native_preview.is_none() && sample_preview.is_none()
            && let Some(preview) = &mut chord_map_preview
        {
            preview.mix(&mut output, renderer.project.master_gain);
        }
        shared.chord_map_preview_index.store(
            chord_map_preview
                .as_ref()
                .and_then(|preview| preview.active_index())
                .map_or(0, |index| index as u32 + 1),
            Ordering::Relaxed,
        );
        if let Some(preview) = &native_preview {
            preview.renderer.publish_channel_meters(&shared);
        } else {
            renderer.publish_channel_meters(&shared);
        }
        let preview_complete = if let Some(preview) = &mut native_preview {
            preview.renderer.preview_complete.take()
        } else {
            renderer.preview_complete.take()
        };
        if let Some(request) = sample_complete.or(preview_complete) {
            let queued = producer.buffer().capacity() - producer.slots();
            let at = std::time::Instant::now()
                + Duration::from_secs_f64((queued + output.len()) as f64 / rate as f64)
                + Duration::from_nanos(shared.output_latency_ns.load(Ordering::Relaxed));
            preview_finish = Some((request, at));
        }
        shared.count_in_beats_remaining.store(
            renderer.count_in_beats_remaining().to_bits(),
            Ordering::Relaxed,
        );
        if let Some(boundary) = renderer.count_in_complete.take() {
            let queued_frames = producer.buffer().capacity() - producer.slots();
            let at = std::time::Instant::now()
                + Duration::from_secs_f64((queued_frames + boundary.offset) as f64 / rate as f64)
                + Duration::from_nanos(shared.output_latency_ns.load(Ordering::Relaxed));
            if let Some(record) = &mut recording
                && matches!(record.capture_start, CaptureStart::CountIn(id) if id == boundary.request)
            {
                record.capture_start = CaptureStart::At(at);
            }
            shared.playing.store(true, Ordering::Relaxed);
            let _ = events.send(EngineEvent::CountInComplete {
                request: boundary.request,
                start_beat: boundary.start_beat,
                at,
            });
        }
        if let Some(session) = &mut loopback_probe {
            let queued_before = producer.buffer().capacity() - producer.slots();
            let now = std::time::Instant::now();
            #[cfg(test)]
            let now = shared.loopback_clock_origin.map_or(now, |origin| {
                // The simulated device dequeues frame n at origin + n / rate.
                let consumed = written_frames.saturating_sub(queued_before as u64);
                origin + Duration::from_secs_f64(consumed as f64 / f64::from(rate))
            });
            session.fill_output(
                &mut output,
                now,
                queued_before,
                rate,
                shared.output_latency_ns.load(Ordering::Relaxed),
            );
        }
        #[cfg(test)]
        { written_frames += output.len() as u64; }
        for frame in output {
            let _ = producer.push(frame);
        }
        let queued_frames = producer.buffer().capacity() - producer.slots();
        shared.queued.store(queued_frames as u64, Ordering::Relaxed);
        let audible_renderer = native_preview
            .as_ref()
            .map_or(&renderer, |preview| &preview.renderer);
        let mut audible_beat = if !audible_renderer.playing && audible_renderer.count_in.is_none() {
            audible_renderer.position
        } else {
            audible_loop_position(
                audible_renderer.position,
                queued_frames,
                Duration::from_nanos(shared.output_latency_ns.load(Ordering::Relaxed)),
                &audible_renderer.tempo,
                rate,
                audible_renderer
                    .project
                    .loop_region
                    .filter(|_| audible_renderer.loop_wrapped),
            )
        };
        if audible_renderer.loop_wrapped {
            count_in_anchor = None;
        }
        if let Some(anchor) = count_in_anchor {
            if audible_beat < anchor {
                audible_beat = anchor;
            } else if audible_renderer.count_in.is_none() {
                count_in_anchor = None;
            }
        }
        shared
            .position
            .store(audible_beat.to_bits(), Ordering::Relaxed);
    }
    // Engine destruction pauses input first. Preserve any callback already
    // delivered before disconnecting the independent WAV writer.
    capture.drain(&mut input, &mut recording, &shared, &events, rate);
    finish_recording(&mut recording, &shared);
    renderer.panic();
    for track in &mut renderer.tracks {
        if let Some(plugin) = &mut track.plugin {
            let _ = plugin.request_editor(false);
        }
    }
}

fn audible_position(
    rendered: f64,
    queued_frames: usize,
    device_latency: Duration,
    tempo: &TempoTimeline,
    rate: u32,
) -> f64 {
    tempo
        .advance_beats(
            rendered,
            -(queued_frames as f64 / rate as f64 + device_latency.as_secs_f64()),
        )
        .max(0.0)
}

fn audible_loop_position(
    rendered: f64,
    queued_frames: usize,
    device_latency: Duration,
    tempo: &TempoTimeline,
    rate: u32,
    wrapped_region: Option<[f64; 2]>,
) -> f64 {
    let seconds = tempo.seconds_at_beat(rendered)
        - queued_frames as f64 / rate as f64
        - device_latency.as_secs_f64();
    if let Some([start, end]) = wrapped_region {
        let begin = tempo.seconds_at_beat(start);
        let length = tempo.seconds_between(start, end);
        if length > 0.0 && seconds < begin {
            return tempo.beat_at_seconds(begin + (seconds - begin).rem_euclid(length));
        }
    }
    audible_position(rendered, queued_frames, device_latency, tempo, rate)
}

/// Stream an offline analysis of the audible arrangement without changing the
/// engine, project, recordings or render caches. `Some(track)` identifies the
/// exact post-effect, latency-compensated, post-fader/pan track contribution;
/// `None` identifies the processed master before the playback output clamp.
///
/// All callbacks use the same sample clock. Offsets start at zero at the first
/// sample at/after `range[0]`; the body ends at the first sample at/after
/// `range[1]`. Rendering warms from beat zero so effects retain arrangement
/// prehistory. A range reaching the last audible clip/valid-cache endpoint also
/// includes the renderer's release/effect tail, bounded to thirty seconds.
/// Capture-only delays align stems with declared master latency, but do not
/// bake creative master processing into individual track contributions.
///
/// Work is limited to 128 tracks, an 8–192 kHz rate, a 120-second requested
/// body, and a twenty-minute timeline endpoint. Each callback contains at most
/// one renderer block. Cancellation is checked before initialization, between
/// blocks and callbacks. Third-party initialization/process calls themselves
/// cannot be interrupted; initialization/render failures are returned.
pub fn analyze_mix_audio(
    project: &Project,
    directory: &Path,
    range: [f64; 2],
    rate: u32,
    cancelled: &AtomicBool,
    mut consume: impl FnMut(Option<Uuid>, u64, &[[f32; 2]]),
) -> Result<(), String> {
    let check_cancel = || {
        if cancelled.load(Ordering::Relaxed) {
            Err("Mix analysis cancelled; project and sources preserved".to_string())
        } else {
            Ok(())
        }
    };
    check_cancel()?;
    project.validate()?;
    if !(8_000..=192_000).contains(&rate) {
        return Err("Mix analysis requires a sample rate between 8 and 192 kHz".into());
    }
    if !range[0].is_finite() || !range[1].is_finite() || range[0] < 0.0 || range[1] <= range[0] {
        return Err("Mix analysis needs a finite, positive beat range".into());
    }
    if project.tracks.len() > 128 {
        return Err("Mix analysis supports up to 128 tracks".into());
    }
    let start_seconds = project.seconds_at_beat(range[0]);
    let end_seconds = project.seconds_at_beat(range[1]);
    if !start_seconds.is_finite()
        || !end_seconds.is_finite()
        || end_seconds > 20.0 * 60.0
        || end_seconds - start_seconds > 120.0 + 1e-9
    {
        return Err(
            "Mix analysis is limited to 120 seconds within the first twenty minutes".into(),
        );
    }
    let runtime_project = external_drum_runtime_project(project);
    let any_solo = runtime_project.tracks.iter().any(|track| track.solo);
    let audible = |track: &Track| !track.muted && (!project.routing.is_empty() || !any_solo || track.solo);
    let source_end = runtime_project
        .tracks
        .iter()
        .filter(|track| audible(track))
        .flat_map(|track| {
            let clip_end = track
                .clips
                .iter()
                .map(|clip| clip.end_beat())
                .fold(0.0_f64, f64::max);
            let cache_end = track
                .render_cache
                .as_ref()
                .filter(|cache| cache.signature == project.render_signature(track))
                .map_or(0.0, |cache| cache.length_beats);
            [clip_end, cache_end]
        })
        .fold(0.0_f64, f64::max);
    if source_end <= 0.0 {
        return Err("There are no audible clips to analyze".into());
    }
    let mut source = project.clone();
    source.loop_region = None;
    for track in &mut source.tracks {
        track.armed = false;
        track.monitor = false;
    }
    check_cancel()?;
    let renderer = Renderer::new(source, directory, rate)?;
    stream_mix_capture(
        renderer,
        [start_seconds, end_seconds],
        range[1] >= source_end - 1e-9,
        check_cancel,
        |track, offset, frames| {
            consume(track, offset, frames);
            Ok(())
        },
    )
}

fn stream_mix_capture(
    mut renderer: Renderer,
    [start_seconds, end_seconds]: [f64; 2],
    include_tail: bool,
    check_cancel: impl Fn() -> Result<(), String>,
    mut consume: impl FnMut(Option<Uuid>, u64, &[[f32; 2]]) -> Result<(), String>,
) -> Result<(), String> {
    renderer.prepare_offline_sources(&check_cancel)?;
    renderer.limit_output = false;
    let rate = renderer.rate;
    let master_latency = renderer.master_effects.latency_frames();
    renderer.mix_capture = Some(Box::new(MixCapture {
        tracks: if let Some(routing) = &renderer.routing {
            let mut stems: Vec<_> = routing.plan.nodes.iter().map(|_| None).collect();
            for (index, id) in routing.terminal_nodes() {
                stems[index] = Some(MixCaptureTrack {
                    id,
                    frames: [[0.0; 2]; BLOCK],
                    master_delay: std::iter::repeat_n([0.0; 2], master_latency).collect(),
                });
            }
            stems
        } else {
            let any_solo = renderer.tracks.iter().any(|track| track.track.solo);
            renderer
                .tracks
                .iter()
                .map(|track| {
                    (!track.track.muted && (!any_solo || track.track.solo)).then(|| MixCaptureTrack {
                        id: track.track.id,
                        frames: [[0.0; 2]; BLOCK],
                        master_delay: std::iter::repeat_n([0.0; 2], master_latency).collect(),
                    })
                })
                .collect()
        },
        offset: 0,
        nonfinite_master: false,
    }));
    renderer.play();
    let latency = renderer.max_latency as u64;
    let first = (start_seconds * f64::from(rate)).ceil() as u64 + latency;
    let body_end = (end_seconds * f64::from(rate)).ceil() as u64 + latency;
    let tail = if include_tail {
        effect_render_tail_frames(&renderer) as u64
    } else {
        0
    };
    let total = body_end + tail;
    let mut block = [[0.0; 2]; BLOCK];
    let mut done = 0u64;
    while done < total {
        check_cancel()?;
        let count = (total - done).min(BLOCK as u64) as usize;
        renderer.render(&[], &mut block[..count])?;
        if renderer
            .mix_capture
            .as_ref()
            .is_some_and(|capture| capture.nonfinite_master)
        {
            return Err("Master processing produced non-finite analysis audio".into());
        }
        let begin = first.saturating_sub(done).min(count as u64) as usize;
        if begin < count {
            let offset = done + begin as u64 - first;
            let capture = renderer
                .mix_capture
                .as_ref()
                .expect("Offline capture is enabled");
            for stem in capture.tracks.iter().flatten() {
                check_cancel()?;
                let frames = &stem.frames[begin..count];
                if frames.iter().flatten().any(|value| !value.is_finite()) {
                    return Err(format!(
                        "Track {} produced non-finite analysis audio",
                        stem.id
                    ));
                }
                consume(Some(stem.id), offset, frames)?;
            }
            check_cancel()?;
            consume(None, offset, &block[begin..count])?;
        }
        done += count as u64;
    }
    check_cancel()?;
    renderer.validate_offline_source_output()
}

pub fn export_wav(
    project: &Project,
    directory: &Path,
    destination: &Path,
    rate: u32,
) -> Result<(), String> {
    render_wave_file(project, directory, destination, rate, false, None)
}

pub fn export_wav_with_cancel(
    project: &Project,
    directory: &Path,
    destination: &Path,
    rate: u32,
    cancelled: &AtomicBool,
) -> Result<(), String> {
    render_wave_file(
        project,
        directory,
        destination,
        rate,
        false,
        Some(cancelled),
    )
}

/// Export a mix or unclipped float stem. High Quality renders fresh sources and
/// the complete effect graph at twice the delivery rate, then uses a centered
/// 97-tap low-pass FIR to decimate without adding timeline delay. Draft uses
/// the delivery rate and valid caches. PCM mixes clip only at final conversion.
pub fn render_export_wav_with_cancel(
    project: &Project,
    directory: &Path,
    destination: &Path,
    rate: u32,
    high_quality: bool,
    float_output: bool,
    cancelled: &AtomicBool,
) -> Result<(), String> {
    render_delivery_wav(
        project, directory, destination,
        crate::export::ExportOptions {
            quality: if high_quality { crate::export::RenderQuality::HighQuality } else { crate::export::RenderQuality::Draft },
            sample_rate: rate,
            ..Default::default()
        },
        float_output, cancelled,
    )
}

pub(crate) fn render_delivery_wav(
    project: &Project,
    directory: &Path,
    destination: &Path,
    options: crate::export::ExportOptions,
    float_output: bool,
    cancelled: &AtomicBool,
) -> Result<(), String> {
    if !(8_000..=192_000).contains(&options.sample_rate) {
        return Err("Export sample rate must be between 8 and 192 kHz".into());
    }
    render_wave_file_inner_range(
        project,
        directory,
        destination,
        options.sample_rate,
        float_output,
        Some(cancelled),
        options.quality == crate::export::RenderQuality::HighQuality,
        options.selection.map(WaveRange::Selection),
    )
    .map(|_| ())
}

/// Freeze one track to an unclipped 32-bit float cache. Mixer controls stay live
/// and original source clips/plugin state remain unchanged in the project.
pub fn render_track_cache(
    project: &Project,
    directory: &Path,
    destination: &Path,
    rate: u32,
) -> Result<(), String> {
    render_track_cache_inner(project, directory, destination, rate, None)
}

pub fn render_track_cache_with_cancel(
    project: &Project,
    directory: &Path,
    destination: &Path,
    rate: u32,
    cancelled: &AtomicBool,
) -> Result<(), String> {
    render_track_cache_inner(project, directory, destination, rate, Some(cancelled))
}

fn render_track_cache_inner(
    project: &Project,
    directory: &Path,
    destination: &Path,
    rate: u32,
    cancelled: Option<&AtomicBool>,
) -> Result<(), String> {
    let source = prepare_frozen_cache_source(project)?;
    // Protect the original cached asset too, before returning to source rendering.
    protect_render_destination(project, directory, destination)?;
    render_wave_file(&source, directory, destination, rate, true, cancelled)
}

/// Render a frozen clip or section region `[start_beat, end_beat]` starting cleanly
/// at `start_beat` into `destination`, returning `render_end_beat` (including effect tail).
pub fn render_region_cache_with_cancel(
    project: &Project,
    directory: &Path,
    destination: &Path,
    start_beat: f64,
    end_beat: f64,
    rate: u32,
    cancelled: &AtomicBool,
) -> Result<f64, String> {
    if !start_beat.is_finite() || !end_beat.is_finite() || start_beat < 0.0 || end_beat <= start_beat
    {
        return Err("Region cache rendering requires a valid [start, end) beat range".into());
    }
    let source = prepare_frozen_cache_source(project)?;
    protect_render_destination(project, directory, destination)?;
    render_wave_file_inner_range(
        &source,
        directory,
        destination,
        rate,
        true,
        Some(cancelled),
        false,
        // The slice owns notes by onset. Render their complete sustain across the section boundary.
        Some(WaveRange::Cache { start: start_beat, end: end_beat.max(source.playback_clip_end_beats()) }),
    )
}

fn prepare_frozen_cache_source(project: &Project) -> Result<Project, String> {
    let shared_source = project.tracks.iter().find(|track| {
        crate::external_drum_rack::is_mt_track(track)
            && track
                .external_drum_rack
                .as_ref()
                .is_some_and(|rack| rack.enabled && rack.shared_instance)
    });
    if project.tracks.len() != 1 && shared_source.is_none() {
        return Err("Track cache rendering requires exactly one source track".into());
    }
    if let Some(source) = shared_source {
        let rack = source
            .external_drum_rack
            .as_ref()
            .expect("Shared source rack");
        if project.tracks.len() == 1 && !rack.bindings.is_empty() {
            return Err(
                "A shared drum cache must include owned MIDI lanes with its parent; the archived source clips are not playback MIDI"
                    .into(),
            );
        }
        if project.tracks.iter().any(|track| {
            track.id != source.id
                && !rack.bindings.iter().any(|binding| {
                    binding.track_id == track.id
                        && crate::external_drum_rack::owned_pad(project, source.id, binding)
                            .is_some()
                })
        }) {
            return Err("A shared drum cache needs its parent and owned MIDI lanes only".into());
        }
    } else if project
        .tracks
        .first()
        .is_some_and(|track| track.external_drum_pad.is_some() && track.plugin.is_none())
    {
        return Err(
            "Freeze the shared drum track; MIDI drum lanes do not own an instrument".into(),
        );
    }
    if project.tracks.is_empty() {
        return Err("Track cache rendering requires exactly one source track".into());
    }
    if shared_source.is_none()
        && crate::external_drum_rack::is_mt_track(&project.tracks[0])
        && project.tracks[0]
            .external_drum_rack
            .as_ref()
            .is_some_and(|rack| rack.enabled)
    {
        return Err(
            "Freeze individual drum pads; the rack source retains its original MIDI and instrument"
                .into(),
        );
    }
    // Shared caches contain the child bus mix, before the parent's rack/fader.
    // Retain owned MIDI lanes and the instrument's physical output bindings,
    // while ordinary mixer buses/sends remain live after freezing.
    let mut source = project.clone();
    source.routing = Default::default();
    source.master_gain = 1.0;
    source.master_effects.clear();
    source.master_automation.clear();
    let source_id = shared_source.map_or(source.tracks[0].id, |track| track.id);
    let track = source
        .find_track_mut(source_id)
        .expect("Validated source track");
    track.gain = 1.0;
    track.pan = 0.0;
    track.muted = false;
    track.solo = false;
    track.effects.clear();
    track.automation.clear();
    track.render_cache = None;
    track.region_caches.clear();
    Ok(source)
}

pub fn protect_render_destination(
    project: &Project,
    directory: &Path,
    destination: &Path,
) -> Result<(), String> {
    if let Ok(dest) = destination.canonicalize() {
        for cache in project
            .tracks
            .iter()
            .filter_map(|t| t.render_cache.as_ref())
        {
            let source = if Path::new(&cache.path).is_absolute() {
                PathBuf::from(&cache.path)
            } else {
                directory.join(&cache.path)
            };
            if source.canonicalize().ok().as_ref() == Some(&dest) {
                return Err(
                    "Export cannot overwrite a track cache; choose a different file".into(),
                );
            }
        }
        for rc in project.tracks.iter().flat_map(|t| &t.region_caches) {
            let source = if Path::new(&rc.path).is_absolute() {
                PathBuf::from(&rc.path)
            } else {
                directory.join(&rc.path)
            };
            if source.canonicalize().ok().as_ref() == Some(&dest) {
                return Err(
                    "Export cannot overwrite a track region cache; choose a different file".into(),
                );
            }
        }
        for clip in project.tracks.iter().flat_map(|t| &t.clips) {
            let active = match &clip.content {
                ClipContent::Audio { path, .. } => Some(path),
                ClipContent::Midi { .. } => None,
            };
            for path in active.into_iter().chain(clip.warp_source.iter().map(|source| &source.path)) {
                let source = Project::resolve_audio_path(path, directory);
                if source.canonicalize().ok().as_ref() == Some(&dest) {
                    return Err(
                        "Export cannot overwrite a source recording; choose a different file"
                            .into(),
                    );
                }
            }
        }
    }
    Ok(())
}

// Instruments which do not report a tail receive two seconds of release time.
// Finite reports can extend that to thirty seconds; infinite tails are bounded
// to the same thirty-second ceiling so offline renders always terminate.
fn bounded_tail_frames(reported: u32, rate: u32) -> usize {
    let baseline = rate as usize * 2;
    let ceiling = rate as usize * 30;
    (reported as usize).max(baseline).min(ceiling)
}

fn effect_render_tail_frames(renderer: &Renderer) -> usize {
    let rate = renderer.rate;
    let track_tails: Vec<_> = renderer
        .tracks
        .iter()
        .map(|track| {
            let plugin = track.plugin.as_ref().map_or(0.0, |plugin| {
                bounded_tail_frames(plugin.tail_samples(), rate) as f64 / rate as f64
                    + track.track.host_release.hold_seconds()
            });
            let native = if track.synth.is_some() {
                track
                    .track
                    .native_instrument
                    .as_ref()
                    .map_or(0.0, NativeInstrument::release_seconds)
            } else {
                0.0
            };
            plugin.max(native)
                + track
                    .drum_audio
                    .as_ref()
                    .map_or(0.0, DrumAudioMixer::tail_seconds)
                + track.effects.tail_seconds_automated(&track.track.automation)
        })
        .collect();
    let total = if let Some(routing) = &renderer.routing {
        let mut tails = vec![0.0_f64; routing.plan.nodes.len()];
        for &node in &routing.plan.order {
            let own = match routing.plan.nodes[node] {
                MixerNode::Track(_) => track_tails[node],
                MixerNode::Bus(id) => renderer.bus_effects[node - routing.plan.track_count]
                    .1
                    .tail_seconds_automated(renderer.effective_project.routing.find_bus(id).map_or(&[], |bus| &bus.automation)),
                MixerNode::Master => renderer.master_effects.tail_seconds_automated(&renderer.effective_project.master_automation),
            };
            tails[node] = (tails[node] + own).min(30.0);
            let route = &routing.plan.routes[node];
            if let Some(destination) = route.output {
                tails[destination] = tails[destination].max(tails[node]);
            }
            for send in route.sends.iter().filter(|send| send.enabled) {
                tails[send.destination] = tails[send.destination].max(tails[node]);
            }
        }
        tails[routing.plan.master]
    } else {
        track_tails.into_iter().fold(0.0_f64, f64::max)
            + renderer.master_effects.tail_seconds_automated(&renderer.effective_project.master_automation)
    };
    let seconds = total.clamp(2.0, 30.0);
    (seconds * rate as f64).ceil() as usize
}

fn render_wave_file(
    project: &Project,
    directory: &Path,
    destination: &Path,
    rate: u32,
    float_cache: bool,
    cancelled: Option<&AtomicBool>,
) -> Result<(), String> {
    render_wave_file_inner(
        project,
        directory,
        destination,
        rate,
        float_cache,
        cancelled,
        false,
    )
}

fn render_wave_file_inner(
    project: &Project,
    directory: &Path,
    destination: &Path,
    rate: u32,
    float_cache: bool,
    cancelled: Option<&AtomicBool>,
    high_quality: bool,
) -> Result<(), String> {
    render_wave_file_inner_range(
        project,
        directory,
        destination,
        rate,
        float_cache,
        cancelled,
        high_quality,
        None,
    )
    .map(|_| ())
}

enum WaveRange {
    Cache { start: f64, end: f64 },
    Selection(crate::export::ExportSelection),
}

#[allow(clippy::too_many_arguments)]
fn render_wave_file_inner_range(
    project: &Project,
    directory: &Path,
    destination: &Path,
    rate: u32,
    float_cache: bool,
    cancelled: Option<&AtomicBool>,
    high_quality: bool,
    range_beats: Option<WaveRange>,
) -> Result<f64, String> {
    let check_cancel = || {
        if cancelled.is_some_and(|token| token.load(Ordering::Relaxed)) {
            Err("Audio render cancelled; existing destination and sources preserved".to_string())
        } else {
            Ok(())
        }
    };
    check_cancel()?;
    if rate == 0 {
        return Err("Render sample rate must be positive".into());
    }
    protect_render_destination(project, directory, destination)?;
    // Runtime projection suppresses owned shared lanes even when a rack is
    // disabled or its parent instrument was replaced. Retained lane caches
    // are archival data, so only independent audible sources need rebuilding.
    let shared_lanes: HashSet<_> = project
        .tracks
        .iter()
        .flat_map(|source| {
            source
                .external_drum_rack
                .iter()
                .filter(|rack| rack.shared_instance)
                .flat_map(move |rack| {
                    rack.bindings.iter().filter_map(move |binding| {
                        crate::external_drum_rack::owned_pad(project, source.id, binding)
                            .map(|pad| pad.id)
                    })
                })
        })
        .collect();
    let mut project = project.clone();
    project.loop_region = None;
    for track in &mut project.tracks {
        track.monitor = false;
        track.armed = false;
        if high_quality {
            // Delivery quality cannot recover the upper-band detail of a
            // previously rendered cache. Rebuild from immutable sources.
            if !track.muted
                && !shared_lanes.contains(&track.id)
                && track.kind == TrackKind::Midi
                && !track.has_instrument()
                && (track.render_cache.is_some() || !track.region_caches.is_empty())
                && track
                    .clips
                    .iter()
                    .any(|clip| !clip.effective_notes().is_empty())
            {
                return Err(format!(
                    "High Quality needs the original instrument on '{}'; load it or choose Draft to use its cache",
                    track.name
                ));
            }
            track.render_cache = None;
            track.region_caches.clear();
        }
    }
    let source_end = project.playback_clip_end_beats();
    if !matches!(range_beats, Some(WaveRange::Cache { .. })) && source_end <= 0.0 {
        return Err("There are no clips to export".into());
    }
    let selection = match range_beats {
        Some(WaveRange::Selection(selection)) => Some(selection),
        _ => None,
    };
    let skip_frames = if let Some(selection) = selection {
        let [start, end] = selection.range;
        if !start.is_finite() || !end.is_finite() || start < 0.0 || end <= start {
            return Err("Export Selection needs a finite, positive beat range".into());
        }
        let first = (project.seconds_at_beat(start) * f64::from(rate)).ceil();
        let last = (project.seconds_at_beat(end) * f64::from(rate)).ceil();
        if !last.is_finite() || first >= last || last >= (usize::MAX / 2) as f64 {
            return Err("Export Selection has an invalid duration at the selected sample rate".into());
        }
        first as usize
    } else {
        0
    };
    let render_rate = if high_quality {
        rate.checked_mul(2).ok_or("Render sample rate overflow")?
    } else {
        rate
    };
    let mut renderer = Renderer::new(project.clone(), directory, render_rate)?;
    renderer.prepare_offline_sources(check_cancel)?;
    if let Some(selection) = selection.filter(|selection| selection.include_tail) {
        // Finish held voices at the boundary and stop feeding future clips.
        // The same DSP graph continues processing the accumulated effect tail.
        let end = selection.range[1];
        for track in &mut renderer.tracks {
            for asset in &mut track.audio {
                asset.end = asset.end.min(end);
            }
            let started: HashSet<_> = track.events.iter()
                .filter(|event| event.on && event.beat < end)
                .map(|event| event.voice_id)
                .collect();
            track.events.retain_mut(|event| {
                if !started.contains(&event.voice_id) {
                    return false;
                }
                event.beat = event.beat.min(end);
                event.release_beat = event.release_beat.min(end);
                true
            });
        }
    }
    renderer.limit_output = !float_cache && !high_quality;
    // Capture only the existing invalid-master flag; no per-track buffers are
    // allocated for an export. The renderer otherwise sanitizes invalid audio
    // for live playback, which must not silently become a successful file.
    renderer.mix_capture = Some(Box::new(MixCapture {
        tracks: renderer.tracks.iter().map(|_| None).collect(),
        offset: 0,
        nonfinite_master: false,
    }));
    let start_beat = match range_beats {
        Some(WaveRange::Cache { start, .. }) => start.max(0.0),
        _ => 0.0,
    };
    if start_beat > 0.0 {
        renderer.seek(start_beat);
    }
    renderer.play();
    let latency = renderer.max_latency;
    let cached_end = renderer
        .tracks
        .iter()
        .filter(|track| track.frozen)
        .map(RenderTrack::frozen_end)
        .fold(0.0_f64, f64::max);
    let end = match range_beats {
        Some(WaveRange::Cache { end, .. }) => end.max(cached_end),
        Some(WaveRange::Selection(selection)) => selection.range[1],
        None => source_end.max(cached_end),
    };
    // Track effects follow instruments and master effects follow their tails;
    // serial tails add instead of truncating a delayed reverb at the first one.
    let tail = if selection.is_none_or(|selection| selection.include_tail) {
        effect_render_tail_frames(&renderer)
    } else {
        0
    };
    let start_seconds = if start_beat > 0.0 {
        project.seconds_at_beat(start_beat)
    } else {
        0.0
    };
    let body_seconds = (project.seconds_at_beat(end) - start_seconds).max(0.0);
    // Orchestra must report an upper bound covering ringing percussion, sustain
    // and long halls. For a full stereo mix, keep rendering that entire window
    // but defer runs of exact PCM silence beyond the arrangement. A later echo
    // flushes the run in full. Explicit selections, stems and freeze buffers
    // retain their frame counts, and silence within the song is never touched.
    let defer_silence_after = if !float_cache && range_beats.is_none()
        && renderer.tracks.iter().any(|track| {
            track.plugin.is_some() && track.track.plugin.as_ref().is_some_and(|p| {
                p.class_id.eq_ignore_ascii_case(crate::plugins::orchestra::CLASS)
            })
        })
    {
        (body_seconds * rate as f64).ceil() as usize
    } else {
        usize::MAX
    };
    let audio_frames = (body_seconds * render_rate as f64).ceil() as usize + tail;
    let render_end_beat = project
        .beat_at_seconds(start_seconds + audio_frames as f64 / render_rate as f64)
        .max(end);
    let output_frames = if high_quality {
        audio_frames.div_ceil(2)
    } else {
        audio_frames
    };
    let total = audio_frames
        + latency
        + if high_quality {
            ExportDecimator::DELAY
        } else {
            0
        };
    let partial = destination.with_file_name(format!("render-{}.partial.wav", Uuid::new_v4()));
    let result = (|| -> Result<(), String> {
        let file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&partial)
            .map_err(|e| e.to_string())?;
        let mut writer = hound::WavWriter::new(
            std::io::BufWriter::new(file),
            hound::WavSpec {
                channels: 2,
                sample_rate: rate,
                bits_per_sample: if float_cache { 32 } else { 24 },
                sample_format: if float_cache {
                    hound::SampleFormat::Float
                } else {
                    hound::SampleFormat::Int
                },
            },
        )
        .map_err(|e| e.to_string())?;
        let mut block = [[0.0; 2]; BLOCK];
        let mut decimator = high_quality.then(ExportDecimator::new);
        let mut delivered_frames = 0usize;
        let mut deferred_frames = 0usize;
        let mut done = 0;
        while done < total {
            check_cancel()?;
            let n = (total - done).min(BLOCK);
            renderer.render(&[], &mut block[..n])?;
            if renderer
                .mix_capture
                .as_ref()
                .is_some_and(|capture| capture.nonfinite_master)
            {
                return Err("Audio processing produced non-finite export audio".into());
            }
            for (i, frame) in block[..n].iter().enumerate() {
                if done + i < latency {
                    continue;
                }
                if frame.iter().any(|value| !value.is_finite()) {
                    return Err("Audio processing produced non-finite export audio".into());
                }
                let frame = if let Some(decimator) = &mut decimator {
                    let Some(frame) = decimator.push(*frame) else {
                        continue;
                    };
                    frame
                } else {
                    *frame
                };
                let deliver = delivered_frames >= skip_frames && delivered_frames < output_frames;
                delivered_frames += 1;
                if !deliver {
                    continue;
                }
                if float_cache {
                    for v in frame {
                        writer.write_sample(v).map_err(|e| e.to_string())?;
                    }
                } else {
                    let pcm = frame.map(|v| (v.clamp(-1.0, 1.0) * 8388607.0).round() as i32);
                    if delivered_frames > defer_silence_after && pcm == [0, 0] {
                        deferred_frames += 1;
                        continue;
                    }
                    for _ in 0..deferred_frames * 2 {
                        writer.write_sample(0_i32).map_err(|e| e.to_string())?;
                    }
                    deferred_frames = 0;
                    for v in pcm {
                        writer.write_sample(v).map_err(|e| e.to_string())?;
                    }
                }
            }
            done += n;
        }
        renderer.validate_offline_source_output()?;
        writer.finalize().map_err(|e| e.to_string())?;
        check_cancel()?;
        std::fs::rename(&partial, destination).map_err(|e| e.to_string())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&partial);
    }
    result.map(|()| render_end_beat)
}

struct ExportDecimator {
    coefficients: [f64; 97],
    history: std::collections::VecDeque<[f32; 2]>,
    input_index: usize,
}
impl ExportDecimator {
    const DELAY: usize = 48;
    fn new() -> Self {
        let mut coefficients = [0.0; 97];
        // A finite transition below the delivery Nyquist frequency prevents
        // ultrasound from folding into audible frequencies during decimation.
        let cutoff = 0.235_f64;
        for (index, coefficient) in coefficients.iter_mut().enumerate() {
            let distance = index as f64 - Self::DELAY as f64;
            let sinc = if distance == 0.0 {
                2.0 * cutoff
            } else {
                (2.0 * std::f64::consts::PI * cutoff * distance).sin()
                    / (std::f64::consts::PI * distance)
            };
            let phase = 2.0 * std::f64::consts::PI * index as f64 / 96.0;
            let window = 0.42 - 0.5 * phase.cos() + 0.08 * (2.0 * phase).cos();
            *coefficient = sinc * window;
        }
        let sum: f64 = coefficients.iter().sum();
        for coefficient in &mut coefficients {
            *coefficient /= sum;
        }
        Self {
            coefficients,
            history: std::iter::repeat_n([0.0; 2], 97).collect(),
            input_index: 0,
        }
    }
    fn push(&mut self, frame: [f32; 2]) -> Option<[f32; 2]> {
        self.history.pop_front();
        self.history.push_back(frame);
        let emit =
            self.input_index >= Self::DELAY && (self.input_index - Self::DELAY).is_multiple_of(2);
        self.input_index += 1;
        if !emit {
            return None;
        }
        let mut output = [0.0_f64; 2];
        for (frame, coefficient) in self.history.iter().zip(self.coefficients) {
            for channel in 0..2 {
                output[channel] += f64::from(frame[channel]) * coefficient;
            }
        }
        Some(output.map(|sample| sample as f32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effects::{AudioEffect, EffectSettings};

    #[test]
    fn negotiated_wasapi_ring_sustains_non_aligned_callbacks_and_whole_render_blocks() {
        let period = 480;
        for endpoint_frames in [period, period * 2, period * 3] {
            let capacity = output_ring_capacity(period, endpoint_frames, AudioBackend::System);
            for configured in [0, 1, 4] {
                let target = output_queue_target(
                    period.max(endpoint_frames),
                    capacity,
                    playback_queue_periods(AudioBackend::System, configured).unwrap(),
                );
                let (mut producer, mut consumer) = RingBuffer::new(capacity);
                for packet in 0..100 {
                    while capacity - producer.slots() < target && producer.slots() >= BLOCK {
                        for _ in 0..BLOCK {
                            producer.push([0.125, -0.25]).unwrap();
                        }
                    }
                    // Include an endpoint-sized callback after a scheduling
                    // gap, as well as regular non-block-aligned periods.
                    let demand = if packet % 7 == 0 {
                        endpoint_frames
                    } else {
                        period
                    };
                    for _ in 0..demand {
                        assert_eq!(consumer.pop().unwrap(), [0.125, -0.25]);
                    }
                }
            }
        }
        assert_eq!(output_ring_capacity(480, 480, AudioBackend::System), 1920);
        assert_eq!(output_ring_capacity(128, 0, AudioBackend::Asio), 1024);
    }

    #[test]
    fn playback_headroom_survives_an_extra_callback_without_worker_replenishment() {
        let period = 480;
        let capacity = period * ASIO_AUTO_PLAYBACK_PERIODS;
        for (backend, configured, expected_periods) in [
            (AudioBackend::System, 0, 2),
            (AudioBackend::Asio, 0, ASIO_AUTO_PLAYBACK_PERIODS),
            (AudioBackend::System, 1, 1),
            (AudioBackend::System, 4, 4),
        ] {
            let periods = playback_queue_periods(backend, configured).unwrap();
            let target = output_queue_target(period, capacity, periods);
            let (mut producer, mut consumer) = RingBuffer::new(capacity);
            // Match the worker's fixed-size pushes. It may exceed the desired
            // target by less than one block, but must never exceed capacity.
            while capacity - producer.slots() < target {
                for _ in 0..BLOCK {
                    producer.push([0.125, -0.25]).unwrap();
                }
            }
            assert_eq!(periods, expected_periods);
            let first = (0..period).filter(|_| consumer.pop().is_ok()).count();
            let reserve = (0..period).filter(|_| consumer.pop().is_ok()).count();
            assert_eq!(first, period);
            if expected_periods > 1 {
                assert_eq!(reserve, period, "Backing lost its reserved callback");
            } else {
                assert!(reserve < period, "One period unexpectedly gained a reserve");
            }
        }
        assert_eq!(output_queue_target(64, 512, 1), BLOCK);
        assert_eq!(output_queue_target(480, 512, 4), 512);
        assert!(playback_queue_periods(AudioBackend::System, 5).is_err());
        let invalid = AudioSettings {
            playback_buffer_periods: 5,
            ..AudioSettings::default()
        };
        assert!(
            Engine::new(invalid)
                .err()
                .unwrap()
                .contains("Playback buffer")
        );
    }

    #[test]
    fn asio_auto_supplies_six_callback_burst_without_changing_explicit_low_latency() {
        let period = BLOCK;
        let capacity = period * ASIO_AUTO_PLAYBACK_PERIODS;
        for (configured, expected_misses) in [(0, 0), (4, 2), (1, 5)] {
            let periods = playback_queue_periods(AudioBackend::Asio, configured).unwrap();
            let target = output_queue_target(period, capacity, periods);
            let (mut producer, mut consumer) = RingBuffer::new(capacity);
            for _ in 0..target {
                producer.push([0.25, -0.25]).unwrap();
            }
            // Model the measured ASIO burst: the worker cannot replenish
            // between these callbacks. A miss remains a real empty ring.
            let missed_callbacks = (0..6)
                .filter(|_| {
                    let mut missed = false;
                    for _ in 0..period {
                        missed |= consumer.pop().is_err();
                    }
                    missed
                })
                .count();
            assert_eq!(missed_callbacks, expected_misses);
        }
    }

    #[test]
    fn sparse_audio_block_rejection_keeps_half_open_boundaries_and_overlap() {
        let mut project = Project::new();
        project.add_track(TrackKind::Audio);
        let mut renderer = Renderer::new(project, Path::new("."), 1_024).unwrap();
        let constant = |value| {
            Arc::new(WaveData {
                sample_rate: 1_024,
                samples: vec![[value; 2]; 1_024],
            })
        };
        let silent_outside = constant(0.875);
        // A large sparse arrangement has many clips outside the current block.
        // Neither those clips nor their sources may bleed into the result.
        for index in 0..2_000 {
            let start = if index < 1_000 { 0.0 } else { 3.0 };
            renderer.tracks[0].audio.push(AudioAsset {
                start,
                end: if index < 1_000 { 2.0 } else { 4.0 },
                offset_seconds: 0.0,
                edit: Default::default(),
                wave: silent_outside.clone(),
            });
        }
        for (start, end, value) in [
            (2.0, 2.0 + 4.0 / 512.0, 0.125),
            (2.0 + 2.0 / 512.0, 2.0 + 4.0 / 512.0, 0.0625),
            (2.0 + 127.0 / 512.0, 3.0, 0.25),
            (2.25, 3.0, 0.875),
        ] {
            renderer.tracks[0].audio.push(AudioAsset {
                start,
                end,
                offset_seconds: 0.0,
                edit: Default::default(),
                wave: constant(value),
            });
        }
        renderer.seek(2.0);
        renderer.play();
        let mut output = [[0.0; 2]; BLOCK];
        renderer.render(&[], &mut output).unwrap();
        assert_eq!(output[0], [0.125; 2]);
        assert_eq!(output[1], [0.125; 2]);
        assert_eq!(output[2], [0.1875; 2]);
        assert_eq!(output[3], [0.1875; 2]);
        assert!(output[4..127].iter().all(|frame| *frame == [0.0; 2]));
        assert_eq!(output[127], [0.25; 2]);
        assert_eq!(renderer.position, 2.25);
        assert_eq!(silent_outside.samples[0], [0.875; 2]);
    }

    #[test]
    fn high_quality_decimation_filters_ultrasound_and_retains_alignment_and_dc() {
        let filter = |frequency: f32| {
            let mut decimator = ExportDecimator::new();
            let mut maximum = 0.0_f32;
            for index in 0..4096 {
                let sample = (std::f32::consts::TAU * frequency * index as f32).sin();
                if let Some(frame) = decimator.push([sample; 2])
                    && index > 256
                {
                    maximum = maximum.max(frame[0].abs());
                }
            }
            maximum
        };
        assert!(filter(0.1) > 0.9);
        assert!(filter(0.35) < 0.001);
        let mut dc = ExportDecimator::new();
        let mut last = [0.0; 2];
        for _ in 0..256 {
            if let Some(frame) = dc.push([0.23, -0.12]) {
                last = frame;
            }
        }
        assert!((last[0] - 0.23).abs() < 1e-6);
        assert!((last[1] + 0.12).abs() < 1e-6);
        let mut impulse = ExportDecimator::new();
        let output = (0..256)
            .filter_map(|index| impulse.push(if index == 100 { [1.0; 2] } else { [0.0; 2] }))
            .collect::<Vec<_>>();
        let maximum = output
            .iter()
            .enumerate()
            .max_by(|a, b| a.1[0].abs().total_cmp(&b.1[0].abs()))
            .unwrap()
            .0;
        assert_eq!(
            maximum, 50,
            "Centered FIR must not delay the exported timeline"
        );
    }

    fn native_synth_project(start_beat: f64, length_beats: f64) -> (Project, Uuid) {
        let mut project = Project::new();
        let id = project.add_track(TrackKind::Midi);
        let track = project.find_track_mut(id).unwrap();
        let mut settings = crate::synth::SynthSettings::default();
        settings.amp.release_ms = 30.0;
        track.native_instrument = Some(NativeInstrument::Synth(settings));
        track.clips.push(crate::model::Clip::midi(
            "Native synth test",
            0.0,
            start_beat + length_beats,
            vec![crate::model::Note {
                pitch: 60,
                start_beat,
                length_beats,
                velocity: 0.8,
                string_position: None,
            }],
        ));
        (project, id)
    }

    fn native_drums_project(pitch: u8) -> (Project, Uuid) {
        let mut project = Project::new();
        let id = project.add_track(TrackKind::Midi);
        let track = project.find_track_mut(id).unwrap();
        let settings = crate::drums::DrumSettings {
            room_mix: 0.0,
            humanize: 0.0,
            ..Default::default()
        };
        track.native_instrument = Some(NativeInstrument::Drums(settings.into()));
        track.clips.push(crate::model::Clip::midi(
            "Acoustic drum test",
            0.0,
            0.05,
            vec![crate::model::Note {
                pitch,
                start_beat: 0.0,
                length_beats: 0.05,
                velocity: 0.8,
                string_position: None,
            }],
        ));
        (project, id)
    }

    fn has_native_audio(output: &[[f32; 2]]) -> bool {
        output.iter().flatten().any(|sample| sample.abs() > 1e-5)
    }

    #[test]
    #[ignore = "Requires a Windows output and DAW_TEST_PROJECT; output is muted"]
    #[cfg(feature = "ui-screenshot")]
    fn wasapi_project_callback_continuity_silent() {
        let project_path = PathBuf::from(
            std::env::var_os("DAW_TEST_PROJECT").expect("Set DAW_TEST_PROJECT to a saved project"),
        );
        let original = std::fs::read(&project_path).unwrap();
        let project = Project::load(&project_path).unwrap();
        let mut settings = AudioSettings::default();
        if let Some(path) = std::env::var_os("DAW_TEST_AUDIO_SETTINGS") {
            settings = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        }
        assert_eq!(settings.backend, AudioBackend::System);
        if let Ok(output) = std::env::var("DAW_TEST_OUTPUT_DEVICE") {
            settings.output_device = Some(output);
        }
        eprintln!("WASAPI devices: {:?}", device_names());
        if std::env::var_os("DAW_TEST_SWITCH_FROM_ASIO").is_some() {
            let asio = Engine::new(AudioSettings {
                backend: AudioBackend::Asio,
                input_device: Some("ASIO4ALL v2".into()),
                output_device: Some("ASIO4ALL v2".into()),
                raw_input: false,
                ..settings.clone()
            })
            .unwrap();
            asio.shared.validation_silent.store(true, Ordering::SeqCst);
            thread::sleep(Duration::from_millis(250));
            drop(asio);
        }
        let engine = Engine::new(settings).unwrap();
        engine
            .shared
            .validation_silent
            .store(true, Ordering::SeqCst);
        engine.update_project(&project, project_path.parent().unwrap());
        let loading = std::time::Instant::now();
        while engine.flush().is_err() {
            assert!(
                loading.elapsed() < Duration::from_secs(60),
                "Project did not finish loading"
            );
        }
        engine.play();
        engine.flush().unwrap();
        thread::sleep(Duration::from_secs(2));
        let initial = engine.status();
        let initial_frames = engine.shared.output_frames_consumed.load(Ordering::Relaxed);
        let started = std::time::Instant::now();
        let mut peak = initial.output_peak;
        for _ in 0..100 {
            thread::sleep(Duration::from_millis(100));
            peak = peak.max(engine.status().output_peak);
        }
        let elapsed = started.elapsed().as_secs_f64();
        let final_status = engine.status();
        let frame_delta = engine
            .shared
            .output_frames_consumed
            .load(Ordering::Relaxed)
            .saturating_sub(initial_frames);
        let clock_ratio = frame_delta as f64 / elapsed / f64::from(engine.settings.sample_rate);
        let delta = final_status.underruns.saturating_sub(initial.underruns);
        let report = serde_json::json!({
            "output":engine.output_name,"sample_rate":engine.settings.sample_rate,
            "requested_buffer":engine.settings.buffer_size,
            "engine_period_frames":final_status.output_engine_period,
            "endpoint_buffer_frames":engine.shared.output_max_callback_frames.load(Ordering::Relaxed),
            "callback_frames":final_status.output_buffer_frames,
            "queue_target_frames":final_status.output_target_frames,
            "seconds":elapsed,"callback_clock_ratio":clock_ratio,
            "underruns_start":initial.underruns,"underruns_delta":delta,"peak":peak,
            "position_start_beats":initial.position_beats,
            "position_end_beats":final_status.position_beats,
            "render_calls":engine.shared.test_render_calls.load(Ordering::Relaxed),
            "render_max_ms":engine.shared.test_render_max_ns.load(Ordering::Relaxed) as f64 / 1e6,
            "callback_gap_max_ms":engine.shared.test_callback_gap_max_ns.load(Ordering::Relaxed) as f64 / 1e6,
        });
        eprintln!("{report}");
        if let Some(path) = std::env::var_os("DAW_TEST_CONTINUITY_REPORT") {
            std::fs::write(path, serde_json::to_vec_pretty(&report).unwrap()).unwrap();
        }
        engine.stop();
        engine.flush().unwrap();
        drop(engine);
        assert!(
            peak > 1e-5,
            "The project's actual audio must reach the callback"
        );
        assert!(
            (0.95..1.05).contains(&clock_ratio),
            "Device clock changed playback speed: {report}"
        );
        assert_eq!(delta, 0, "Playback repeatedly starved: {report}");
        assert_eq!(std::fs::read(&project_path).unwrap(), original);
    }

    #[test]
    #[ignore = "Requires a Windows audio output; plays a quiet synthetic load fixture"]
    fn real_audio_native_load_and_sparse_timeline_keep_backing_continuous() {
        let directory = tempfile::tempdir().unwrap();
        let settings_path = std::env::var_os("DAW_TEST_AUDIO_SETTINGS")
            .expect("Set DAW_TEST_AUDIO_SETTINGS to isolated device settings");
        let settings: AudioSettings =
            serde_json::from_slice(&std::fs::read(settings_path).unwrap()).unwrap();
        let engine = Engine::new(settings).unwrap();
        let mut project = Project::new();
        project.name = "Synthetic continuity probe".into();
        project.master_gain = 0.05;
        project.loop_region = Some([0.0, 16.0]);
        for index in 0..8 {
            let id = project.add_track(TrackKind::Midi);
            let track = project.find_track_mut(id).unwrap();
            track.native_instrument = Some(NativeInstrument::Synth(Default::default()));
            track.gain = 0.15;
            track.clips.push(crate::model::Clip::midi(
                "Synthetic chord",
                0.0,
                16.0,
                [48, 55, 60]
                    .into_iter()
                    .map(|pitch| crate::model::Note {
                        pitch: pitch + index % 3,
                        velocity: 0.4,
                        start_beat: 0.0,
                        length_beats: 15.5,
                        string_position: None,
                    })
                    .collect(),
            ));
            if index < 2 {
                track.effects.push(crate::effects::AudioEffect::new(
                    crate::effects::EffectKind::Reverb,
                ));
            }
        }
        let source = directory.path().join("sparse.wav");
        let mut writer = hound::WavWriter::create(
            &source,
            hound::WavSpec {
                channels: 1,
                sample_rate: 48000,
                bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float,
            },
        )
        .unwrap();
        for _ in 0..480 {
            writer.write_sample(0.1_f32).unwrap();
        }
        writer.finalize().unwrap();
        let original_source = std::fs::read(&source).unwrap();
        let audio_id = project.add_track(TrackKind::Audio);
        project
            .add_recorded_audio(&source, audio_id, 32.0, None)
            .unwrap();
        let template = project.find_track(audio_id).unwrap().clips[0].clone();
        for index in 1..2000 {
            let mut clip = template.clone();
            clip.id = Uuid::new_v4();
            clip.start_beat += index as f64 * 2.0;
            project.find_track_mut(audio_id).unwrap().clips.push(clip);
        }
        let original_project = serde_json::to_vec(&project).unwrap();
        engine.update_project(&project, directory.path());
        engine.flush().unwrap();
        engine.play();
        thread::sleep(Duration::from_secs(2));
        let initial = engine.status();
        let mut peak = initial.output_peak;
        for _ in 0..50 {
            thread::sleep(Duration::from_millis(100));
            peak = peak.max(engine.status().output_peak);
        }
        let final_status = engine.status();
        engine.stop();
        engine.flush().unwrap();
        let delta = final_status.underruns.saturating_sub(initial.underruns);
        eprintln!(
            "{}",
            serde_json::json!({"fixture":"synthetic", "native_tracks":8, "voices":24, "reverbs":2, "inactive_audio_clips":2000, "sample_rate":engine.settings.sample_rate, "callback_frames":final_status.output_engine_period, "queue_target_frames":final_status.output_target_frames, "steady_seconds":5, "underruns_delta":delta, "output_peak":peak})
        );
        assert!(peak > 1e-5 && final_status.position_beats > initial.position_beats);
        assert_eq!(
            delta, 0,
            "backing continuity under this controlled native load"
        );
        assert_eq!(std::fs::read(&source).unwrap(), original_source);
        assert_eq!(serde_json::to_vec(&project).unwrap(), original_project);
    }

    #[test]
    fn native_drums_stopped_audition_ignores_note_off_and_closed_hat_chokes_open_hat() {
        let (mut project, id) = native_drums_project(46);
        project.find_track_mut(id).unwrap().clips.clear();
        let mut actual = Renderer::new(project.clone(), Path::new("."), 48_000).unwrap();
        let mut held = Renderer::new(project, Path::new("."), 48_000).unwrap();
        assert_eq!(actual.max_latency, 0);
        actual.queue_live_note(id, 46, 0.8, true);
        held.queue_live_note(id, 46, 0.8, true);
        let mut a = [[0.0; 2]; 1_024];
        let mut b = a;
        actual.render(&[], &mut a).unwrap();
        held.render(&[], &mut b).unwrap();
        assert!(has_native_audio(&a));
        assert_eq!(a, b);
        actual.queue_live_note(id, 46, 0.0, false);
        actual.render(&[], &mut a).unwrap();
        held.render(&[], &mut b).unwrap();
        assert_eq!(
            a, b,
            "A drum hit must decay naturally after a MIDI note-off"
        );
        actual.queue_live_note(id, 42, 0.8, true);
        actual.render(&[], &mut a).unwrap();
        assert!(has_native_audio(&a));
        assert_eq!(
            actual.tracks[0]
                .synth
                .as_ref()
                .unwrap()
                .active_voice_count(),
            1,
            "The closed hat must choke the open hat without stopping its own hit"
        );
        assert_eq!(actual.position, 0.0);
        assert!(!actual.playing);
        actual.panic();
        actual.render(&[], &mut a).unwrap();
        assert_eq!(
            actual.tracks[0]
                .synth
                .as_ref()
                .unwrap()
                .active_voice_count(),
            0
        );
        assert!(!has_native_audio(&a));
    }

    #[test]
    fn native_drums_unrelated_edit_preserves_hit_but_native_kind_switch_clears_it() {
        let (mut project, id) = native_drums_project(49);
        project.find_track_mut(id).unwrap().clips.clear();
        let mut actual = Renderer::new(project.clone(), Path::new("."), 48_000).unwrap();
        let mut reference = Renderer::new(project.clone(), Path::new("."), 48_000).unwrap();
        actual.queue_live_note(id, 49, 0.8, true);
        reference.queue_live_note(id, 49, 0.8, true);
        let mut a = [[0.0; 2]; 1_024];
        let mut b = a;
        actual.render(&[], &mut a).unwrap();
        reference.render(&[], &mut b).unwrap();
        project.name = "Rename during a ringing crash".into();
        actual.set_project(project.clone(), Path::new(".")).unwrap();
        actual.render(&[], &mut a).unwrap();
        reference.render(&[], &mut b).unwrap();
        assert_eq!(a, b, "Unrelated edits must retain the ringing drum voice");
        project.find_track_mut(id).unwrap().native_instrument =
            Some(NativeInstrument::Synth(Default::default()));
        actual.set_project(project.clone(), Path::new(".")).unwrap();
        assert!(matches!(
            actual.tracks[0].synth,
            Some(NativeProcessor::Synth(_))
        ));
        assert_eq!(
            actual.tracks[0]
                .synth
                .as_ref()
                .unwrap()
                .active_voice_count(),
            0
        );
        actual.render(&[], &mut a).unwrap();
        assert!(!has_native_audio(&a));
        actual.queue_live_note(id, 60, 0.8, true);
        actual.render(&[], &mut a).unwrap();
        assert!(has_native_audio(&a));
        project.find_track_mut(id).unwrap().native_instrument =
            Some(NativeInstrument::Drums(Default::default()));
        actual.set_project(project, Path::new(".")).unwrap();
        assert!(matches!(
            actual.tracks[0].synth,
            Some(NativeProcessor::Drums(_))
        ));
        assert_eq!(
            actual.tracks[0]
                .synth
                .as_ref()
                .unwrap()
                .active_voice_count(),
            0
        );
        actual.render(&[], &mut a).unwrap();
        assert!(!has_native_audio(&a));
    }

    #[test]
    fn native_drums_recording_releases_sequence_hit_and_preserves_live_crash() {
        let (mut project, id) = native_drums_project(38);
        if let ClipContent::Midi { notes } = &mut project.tracks[0].clips[0].content {
            notes[0].length_beats = 2.0;
        }
        project.tracks[0].clips[0].length_beats = 2.0;
        let mut renderer = Renderer::new(project, Path::new("."), 48_000).unwrap();
        renderer.play();
        renderer.queue_live_note(id, 49, 0.8, true);
        let mut output = [[0.0; 2]; 1_024];
        renderer.render(&[], &mut output).unwrap();
        assert_eq!(
            renderer.tracks[0]
                .synth
                .as_ref()
                .unwrap()
                .active_voice_count(),
            2
        );
        renderer.set_midi_recording_tracks(HashSet::from([id]));
        renderer.render(&[], &mut output).unwrap();
        assert_eq!(
            renderer.tracks[0]
                .synth
                .as_ref()
                .unwrap()
                .active_voice_count(),
            1
        );
        assert!(
            has_native_audio(&output),
            "Live cymbal must survive sequence release"
        );
    }

    #[test]
    fn native_drums_export_preserves_cymbal_decay_after_a_short_midi_note() {
        let directory = tempfile::tempdir().unwrap();
        let (mut project, id) = native_drums_project(49);
        let Some(NativeInstrument::Drums(settings)) =
            &mut project.find_track_mut(id).unwrap().native_instrument
        else {
            panic!("Drum fixture");
        };
        settings.pieces[crate::drums::DrumPiece::Crash.index()].decay = 1.4;
        let expected_tail = settings.tail_seconds();
        let source = serde_json::to_vec(&project).unwrap();
        let destination = directory.path().join("acoustic-crash-export.wav");
        export_wav(&project, directory.path(), &destination, 48_000).unwrap();
        let wave = load_wave(destination).unwrap();
        assert!(wave.duration_seconds() >= 0.025 + expected_tail.min(30.0));
        assert!(
            has_native_audio(&wave.samples[120_000..124_096]),
            "The crash decay must remain audible beyond the ordinary two-second export tail"
        );
        assert_eq!(serde_json::to_vec(&project).unwrap(), source);
    }

    #[test]
    fn native_drums_freeze_renders_before_track_effects_and_reuses_float_cache() {
        let directory = tempfile::tempdir().unwrap();
        let (mut project, _) = native_drums_project(38);
        project.tracks[0]
            .effects
            .push(effect(EffectSettings::Gain { gain_db: 6.0 }));
        project
            .master_effects
            .push(effect(EffectSettings::Gain { gain_db: -6.0 }));
        use crate::automation::{AutomationCurve, AutomationLane, AutomationTarget};
        for lanes in [&mut project.tracks[0].automation, &mut project.master_automation] {
            let mut gain = AutomationLane::new(AutomationTarget::Volume);
            gain.insert_or_update_point(0.0, 0.5, AutomationCurve::Step, None);
            lanes.push(gain);
        }
        let mut mix = AutomationLane::new(AutomationTarget::FxMix { effect: project.tracks[0].effects[0].id });
        mix.insert_or_update_point(0.0, 0.4, AutomationCurve::Step, None);
        project.tracks[0].automation.push(mix);
        let mut live = Renderer::new(project.clone(), directory.path(), 48_000).unwrap();
        live.play();
        let cache_path = directory.path().join("acoustic-drums-cache.wav");
        render_track_cache(&project, directory.path(), &cache_path, 48_000).unwrap();
        let wave = load_wave(&cache_path).unwrap();
        assert!(has_native_audio(&wave.samples));
        let signature = project.render_signature(&project.tracks[0]);
        project.tracks[0].render_cache = Some(crate::model::TrackRenderCache {
            path: cache_path.to_string_lossy().into_owned(),
            signature,
            length_beats: project.beat_at_seconds(wave.duration_seconds()),
            storage: crate::cache::CacheStorage::Persistent,
        });
        let mut frozen = Renderer::new(project, directory.path(), 48_000).unwrap();
        assert!(frozen.tracks[0].frozen);
        assert!(frozen.tracks[0].synth.is_none());
        frozen.play();
        let mut actual = [[0.0; 2]; 4_096];
        let mut expected = actual;
        live.render(&[], &mut expected).unwrap();
        frozen.render(&[], &mut actual).unwrap();
        for (a, b) in actual.iter().flatten().zip(expected.iter().flatten()) {
            assert!(
                (a - b).abs() < 1e-6,
                "Freeze must apply the user's effects exactly once"
            );
        }
    }

    #[test]
    fn runtime_monitor_thaws_instrument_without_discarding_saved_cache_or_affecting_offline() {
        let directory = tempfile::tempdir().unwrap();
        let (mut project, id) = native_synth_project(0.0, 1.0);
        let cache_path = directory.path().join("monitor-thaw.wav");
        render_track_cache(&project, directory.path(), &cache_path, 48_000).unwrap();
        let bytes = std::fs::read(&cache_path).unwrap();
        let wave = load_wave(&cache_path).unwrap();
        project.tracks[0].render_cache = Some(crate::model::TrackRenderCache {
            path: cache_path.to_string_lossy().into_owned(),
            signature: project.render_signature(&project.tracks[0]),
            length_beats: project.beat_at_seconds(wave.duration_seconds()),
            storage: crate::cache::CacheStorage::Persistent,
        });
        let mut runtime = Renderer::new(Project::new(), directory.path(), 48_000).unwrap();
        runtime.live_inputs_active = true;
        for (armed, monitor) in [(true, false), (false, true)] {
            project.tracks[0].armed = armed;
            project.tracks[0].monitor = monitor;
            let saved = serde_json::to_vec(&project).unwrap();
            runtime
                .set_project(project.clone(), directory.path())
                .unwrap();
            assert!(!runtime.tracks[0].frozen);
            assert!(runtime.tracks[0].synth.is_some());
            runtime.queue_live_note(id, 60, 0.8, true);
            let mut output = [[0.0; 2]; 1_024];
            runtime.render(&[], &mut output).unwrap();
            assert!(has_native_audio(&output));
            assert_eq!(serde_json::to_vec(&runtime.project).unwrap(), saved);
            let offline = Renderer::new(project.clone(), directory.path(), 48_000).unwrap();
            assert!(
                offline.tracks[0].frozen,
                "Offline cache policy ignores track arm"
            );
        }
        project.tracks[0].armed = false;
        project.tracks[0].monitor = false;
        runtime
            .set_project(project.clone(), directory.path())
            .unwrap();
        assert!(runtime.tracks[0].frozen);
        assert!(runtime.tracks[0].synth.is_none());
        assert!(runtime.project.tracks[0].render_cache.is_some());
        assert_eq!(std::fs::read(cache_path).unwrap(), bytes);
    }

    #[test]
    fn runtime_missing_instrument_preserves_cached_backing_and_reports_load_failure() {
        let directory = tempfile::tempdir().unwrap();
        let (mut project, _) = native_synth_project(0.0, 1.0);
        let cache_path = directory.path().join("missing-plugin-backing.wav");
        render_track_cache(&project, directory.path(), &cache_path, 48_000).unwrap();
        let wave = load_wave(&cache_path).unwrap();
        project.tracks[0].native_instrument = None;
        project.tracks[0].plugin = Some(crate::model::PluginRef {
            path: directory
                .path()
                .join("missing-instrument.vst3")
                .to_string_lossy()
                .into_owned(),
            class_id: "00000000000000000000000000000000".into(),
            name: "Missing instrument".into(),
            state: Vec::new(),
            parameters: Default::default(),
        });
        project.tracks[0].armed = true;
        project.tracks[0].render_cache = Some(crate::model::TrackRenderCache {
            path: cache_path.to_string_lossy().into_owned(),
            signature: project.render_signature(&project.tracks[0]),
            length_beats: project.beat_at_seconds(wave.duration_seconds()),
            storage: crate::cache::CacheStorage::Persistent,
        });
        project
            .validate()
            .expect("Missing-plugin fixture must reach instrument loading");
        let mut runtime = Renderer::new(Project::new(), directory.path(), 48_000).unwrap();
        runtime.live_inputs_active = true;
        runtime
            .set_project(project.clone(), directory.path())
            .unwrap();
        assert!(runtime.tracks[0].frozen);
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while runtime.tracks[0].instrument_startup.is_some() && std::time::Instant::now() < deadline
        {
            runtime.poll_instrument_startups();
            thread::sleep(Duration::from_millis(1));
        }
        assert!(runtime.tracks[0].instrument_failure.is_some());
        assert!(
            runtime
                .instrument_events
                .iter()
                .any(|event| matches!(event, EngineEvent::InstrumentFailed { .. }))
        );
        runtime
            .set_project(project.clone(), directory.path())
            .unwrap();
        assert!(
            runtime.tracks[0].instrument_startup.is_none(),
            "A failed reference must not retry on an ordinary project sync"
        );
        runtime.play();
        let mut output = [[0.0; 2]; 1_024];
        runtime.render(&[], &mut output).unwrap();
        assert!(has_native_audio(&output));
        assert_eq!(
            serde_json::to_vec(&runtime.project).unwrap(),
            serde_json::to_vec(&project).unwrap()
        );
    }

    fn startup_fixture_reference(name: &str) -> crate::model::PluginRef {
        crate::model::PluginRef {
            path: format!("{name}.vst3"),
            class_id: "00000000000000000000000000000000".into(),
            name: name.into(),
            state: Vec::new(),
            parameters: Default::default(),
        }
    }

    #[test]
    fn stopped_worker_replenishes_output_while_a_live_instrument_is_loading() {
        let shared = Arc::new(Shared::default());
        shared.running.store(true, Ordering::Relaxed);
        shared
            .output_engine_period
            .store(BLOCK as u32, Ordering::Relaxed);
        shared.output_buffer_periods.store(4, Ordering::Relaxed);
        let (commands, receiver) = unbounded();
        let (events, received_events) = unbounded();
        let (mut producer, mut consumer) = RingBuffer::new(BLOCK * 8);
        let (_capture, input) = RingBuffer::new(BLOCK);
        let (started, load_started) = bounded(1);
        let (release, load_release) = bounded(1);
        let loader: instrument_startup::InstrumentLoader = Arc::new(move |_, _| {
            started.send(()).unwrap();
            load_release.recv_timeout(Duration::from_secs(3)).unwrap();
            Err("Injected stopped-worker startup failure".into())
        });
        let worker_shared = shared.clone();
        let worker = thread::spawn(move || {
            instrument_startup::set_test_loader(loader);
            render_worker(
                receiver,
                events,
                worker_shared,
                &mut producer,
                input,
                48_000,
            );
        });
        let mut project = Project::new();
        let track = project.add_track(TrackKind::Midi);
        project.find_track_mut(track).unwrap().plugin =
            Some(startup_fixture_reference("Slow stopped instrument"));
        commands
            .send(Command::Project(project, PathBuf::from("."), 0))
            .unwrap();
        load_started.recv_timeout(Duration::from_secs(1)).unwrap();
        let started = std::time::Instant::now();
        let mut consumed = 0;
        let mut last_frame = started;
        let mut maximum_gap = Duration::ZERO;
        while started.elapsed() < Duration::from_millis(150) {
            let mut received = false;
            while let Ok(frame) = consumer.pop() {
                assert!(frame.iter().all(|sample| sample.is_finite()));
                consumed += 1;
                received = true;
            }
            if received {
                let now = std::time::Instant::now();
                maximum_gap = maximum_gap.max(now.duration_since(last_frame));
                last_frame = now;
            }
            if let Some(worker) = shared.render_thread.get() {
                worker.unpark();
            }
            thread::sleep(Duration::from_millis(1));
        }
        release.send(()).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(1);
        let mut failed = false;
        while !failed && std::time::Instant::now() < deadline {
            while consumer.pop().is_ok() {}
            for event in received_events.try_iter() {
                failed |= matches!(event, EngineEvent::InstrumentFailed { track_id, .. } if track_id == track);
            }
            thread::sleep(Duration::from_millis(1));
        }
        commands.send(Command::Shutdown).unwrap();
        assert!(finish_worker(worker, Duration::from_secs(1)));
        assert!(
            consumed >= BLOCK * 16,
            "Stopped loading worker failed to supply its ring: {consumed} frames"
        );
        assert!(
            maximum_gap < Duration::from_millis(100),
            "Output stalled while loading: {maximum_gap:?}"
        );
        assert!(failed, "Startup failure was never reported");
    }

    #[test]
    fn slow_live_instrument_startup_keeps_existing_backing_rendering() {
        let (mut project, _) = native_synth_project(0.0, 32.0);
        let mut renderer = Renderer::new(project.clone(), Path::new("."), 48_000).unwrap();
        renderer.live_inputs_active = true;
        let (started, startup_started) = bounded(1);
        let (release, startup_release) = bounded(1);
        renderer.instrument_loader = Some(Arc::new(move |_, _| {
            started.send(()).unwrap();
            startup_release
                .recv_timeout(Duration::from_secs(2))
                .unwrap();
            Err("Injected unavailable instrument".into())
        }));
        let second = project.add_track(TrackKind::Midi);
        project.find_track_mut(second).unwrap().plugin =
            Some(startup_fixture_reference("Slow second instrument"));
        let at = std::time::Instant::now();
        renderer.set_project(project, Path::new(".")).unwrap();
        assert!(
            at.elapsed() < Duration::from_millis(250),
            "Construction waited for the loader"
        );
        startup_started
            .recv_timeout(Duration::from_secs(1))
            .unwrap();
        renderer.play();
        let mut output = [[0.0; 2]; BLOCK];
        let mut audible = false;
        for _ in 0..64 {
            renderer.poll_instrument_startups();
            renderer.render(&[], &mut output).unwrap();
            audible |= has_native_audio(&output);
        }
        assert!(
            audible,
            "A pending second instrument interrupted the first track"
        );
        assert!(renderer.position > 0.0);
        assert!(renderer.tracks[1].instrument_startup.is_some());
        assert!(!renderer.instrument_events.iter().any(|event| matches!(event, EngineEvent::InstrumentReady { track_id, .. } if *track_id == second)));
        release.send(()).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(1);
        while renderer.tracks[1].instrument_startup.is_some()
            && std::time::Instant::now() < deadline
        {
            renderer.poll_instrument_startups();
            thread::sleep(Duration::from_millis(1));
        }
        assert!(renderer.tracks[1].instrument_failure.is_some());
    }

    #[test]
    fn failed_live_instrument_does_not_retry_until_reference_changes() {
        let mut renderer = Renderer::new(Project::new(), Path::new("."), 48_000).unwrap();
        renderer.live_inputs_active = true;
        let loads = Arc::new(AtomicU32::new(0));
        let loader_loads = loads.clone();
        renderer.instrument_loader = Some(Arc::new(move |_, _| {
            loader_loads.fetch_add(1, Ordering::Relaxed);
            Err("Injected failure".into())
        }));
        let mut project = Project::new();
        let track = project.add_track(TrackKind::Midi);
        project.find_track_mut(track).unwrap().plugin =
            Some(startup_fixture_reference("Unavailable instrument"));
        renderer
            .set_project(project.clone(), Path::new("."))
            .unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(1);
        while renderer.tracks[0].instrument_startup.is_some()
            && std::time::Instant::now() < deadline
        {
            renderer.poll_instrument_startups();
            thread::sleep(Duration::from_millis(1));
        }
        assert!(renderer.tracks[0].instrument_failure.is_some());
        for index in 0..8 {
            project.tracks[0].gain = 0.1 + index as f32 * 0.05;
            renderer
                .set_project(project.clone(), Path::new("."))
                .unwrap();
        }
        assert_eq!(loads.load(Ordering::Relaxed), 1);
        assert_eq!(
            renderer
                .instrument_events
                .iter()
                .filter(|event| matches!(event, EngineEvent::InstrumentFailed { .. }))
                .count(),
            1
        );
        renderer.retry_failed_instrument(track);
        renderer
            .set_project(project.clone(), Path::new("."))
            .unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(1);
        while loads.load(Ordering::Relaxed) < 2 && std::time::Instant::now() < deadline {
            thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(loads.load(Ordering::Relaxed), 2);
        let epoch = renderer.tracks[0]
            .instrument_startup
            .as_ref()
            .unwrap()
            .request
            .epoch;
        renderer.retry_failed_instrument(track);
        assert_eq!(
            renderer.tracks[0]
                .instrument_startup
                .as_ref()
                .unwrap()
                .request
                .epoch,
            epoch,
            "Retry must not restart a pending load"
        );
        let deadline = std::time::Instant::now() + Duration::from_secs(1);
        while renderer.tracks[0].instrument_startup.is_some()
            && std::time::Instant::now() < deadline
        {
            renderer.poll_instrument_startups();
            thread::sleep(Duration::from_millis(1));
        }
        project.tracks[0].plugin.as_mut().unwrap().state = vec![1, 2, 3];
        renderer.set_project(project, Path::new(".")).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(1);
        while loads.load(Ordering::Relaxed) < 3 && std::time::Instant::now() < deadline {
            thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(loads.load(Ordering::Relaxed), 3);
    }

    #[test]
    fn superseded_live_startup_cannot_report_a_stale_failure() {
        let mut renderer = Renderer::new(Project::new(), Path::new("."), 48_000).unwrap();
        renderer.live_inputs_active = true;
        let (started, first_started) = bounded(1);
        let (release, first_release) = bounded(1);
        let first_cancelled = Arc::new(AtomicBool::new(false));
        let loader_cancelled = first_cancelled.clone();
        renderer.instrument_loader = Some(Arc::new(move |request, cancelled| {
            if request.reference.name == "First" {
                started.send(()).unwrap();
                first_release.recv_timeout(Duration::from_secs(2)).unwrap();
                loader_cancelled.store(cancelled.load(Ordering::Acquire), Ordering::Release);
                Err("Stale first failure".into())
            } else {
                Err("Current second failure".into())
            }
        }));
        let mut project = Project::new();
        let track = project.add_track(TrackKind::Midi);
        project.find_track_mut(track).unwrap().plugin = Some(startup_fixture_reference("First"));
        renderer
            .set_project(project.clone(), Path::new("."))
            .unwrap();
        first_started.recv_timeout(Duration::from_secs(1)).unwrap();
        let first_epoch = renderer.tracks[0]
            .instrument_startup
            .as_ref()
            .unwrap()
            .request
            .epoch;
        project.find_track_mut(track).unwrap().plugin = Some(startup_fixture_reference("Second"));
        renderer.set_project(project, Path::new(".")).unwrap();
        assert_ne!(
            renderer.tracks[0]
                .instrument_startup
                .as_ref()
                .unwrap()
                .request
                .epoch,
            first_epoch
        );
        release.send(()).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(1);
        while (!first_cancelled.load(Ordering::Acquire)
            || renderer.tracks[0].instrument_startup.is_some())
            && std::time::Instant::now() < deadline
        {
            renderer.poll_instrument_startups();
            thread::sleep(Duration::from_millis(1));
        }
        assert!(first_cancelled.load(Ordering::Acquire));
        let failures: Vec<_> = renderer
            .instrument_events
            .iter()
            .filter_map(|event| match event {
                EngineEvent::InstrumentFailed { error, .. } => Some(error.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(failures, vec!["Current second failure"]);
    }

    #[test]
    fn monitor_latency_includes_actual_wet_queues_and_dsp_without_double_counting_driver() {
        let shared = Shared::default();
        shared.input_channels.store(2, Ordering::Relaxed);
        shared.monitor_direct_active.store(true, Ordering::Relaxed);
        shared
            .driver_input_latency_frames
            .store(128, Ordering::Relaxed);
        shared
            .driver_output_latency_frames
            .store(256, Ordering::Relaxed);
        shared
            .input_capture_age_ns
            .store(7_000_000, Ordering::Relaxed);
        shared.output_latency_ns.store(4_000_000, Ordering::Relaxed);
        shared.queued.store(512, Ordering::Relaxed);
        assert_eq!(monitor_latency_ms(&shared, 48_000, true), 8.0);
        assert_eq!(monitor_latency_ms(&shared, 48_000, false), 11.0);
        shared.wet_monitoring.store(true, Ordering::Relaxed);
        shared
            .wet_monitor_buffer_frames
            .store(384, Ordering::Relaxed);
        shared
            .wet_monitor_capture_age_ns
            .store(14_000_000, Ordering::Relaxed);
        shared
            .monitor_effect_latency_frames
            .store(2_304, Ordering::Relaxed);
        let expected_asio = (128.0 + 256.0 + 384.0 + 512.0 + 2_304.0) / 48.0;
        assert!((monitor_latency_ms(&shared, 48_000, true) - expected_asio).abs() < 1e-9);
        assert!(
            (monitor_latency_ms(&shared, 48_000, false) - (18.0 + 2_816.0 / 48.0)).abs() < 1e-9
        );
        shared.monitor_direct_active.store(false, Ordering::Relaxed);
        shared.wet_monitoring.store(false, Ordering::Relaxed);
        assert_eq!(monitor_latency_ms(&shared, 48_000, true), 0.0);
        assert_eq!(monitor_latency_ms(&shared, 48_000, false), 0.0);
    }

    #[test]
    fn single_click_audition_emits_audio_and_releases_on_the_sample_clock() {
        let (mut project, id) = native_synth_project(0.0, 1.0);
        project.find_track_mut(id).unwrap().clips.clear();
        let mut renderer = Renderer::new(project, Path::new("."), 48000).unwrap();
        renderer.route_live_note(id, 72, 0.8, true, true);
        let mut opening = [[0.0; 2]; 1024];
        renderer.render(&[], &mut opening).unwrap();
        assert!(has_native_audio(&opening));
        assert_eq!(renderer.tracks[0].audition_releases.len(), 1);
        renderer.render(&[], &mut vec![[0.0; 2]; 7000]).unwrap();
        assert!(renderer.tracks[0].audition_releases.is_empty());
        assert_eq!(renderer.position, 0.0);
    }

    #[test]
    fn native_synth_live_audition_works_stopped_without_transport_or_latency() {
        let (mut project, id) = native_synth_project(0.0, 1.0);
        project.find_track_mut(id).unwrap().clips.clear();
        let mut renderer = Renderer::new(project, Path::new("."), 48_000).unwrap();
        assert!(renderer.tracks[0].plugin.is_none());
        assert!(renderer.tracks[0].synth.is_some());
        assert_eq!(renderer.max_latency, 0);
        let mut output = [[0.0; 2]; 1_024];
        renderer.render(&[], &mut output).unwrap();
        assert!(!has_native_audio(&output));
        renderer.queue_live_note(id, 60, 0.8, true);
        renderer.render(&[], &mut output).unwrap();
        assert!(has_native_audio(&output));
        assert_eq!(
            renderer.tracks[0]
                .synth
                .as_ref()
                .unwrap()
                .active_voice_count(),
            1
        );
        assert_eq!(renderer.position, 0.0);
        assert!(!renderer.playing);
        renderer.panic();
        renderer.render(&[], &mut output).unwrap();
        assert_eq!(
            renderer.tracks[0]
                .synth
                .as_ref()
                .unwrap()
                .active_voice_count(),
            0
        );
        assert!(!has_native_audio(&output));
    }

    #[test]
    fn native_synth_timeline_respects_offsets_chases_and_seek_clears_voices() {
        // At 120 BPM/48 kHz the note starts exactly 64 samples into the block.
        let (project, _) = native_synth_project(64.0 / 24_000.0, 1.0);
        let mut renderer = Renderer::new(project, Path::new("."), 48_000).unwrap();
        renderer.play();
        let mut output = [[0.0; 2]; 1_024];
        renderer.render(&[], &mut output).unwrap();
        assert!(!has_native_audio(&output[..64]));
        assert!(has_native_audio(&output[64..]));
        renderer.seek(0.5);
        renderer.render(&[], &mut output).unwrap();
        assert!(has_native_audio(&output), "Seek must chase the held note");
        renderer.seek(2.0);
        renderer.render(&[], &mut output).unwrap();
        assert!(
            !has_native_audio(&output),
            "Seek past the note must clear voices"
        );
        renderer.stop();
        renderer.render(&[], &mut output).unwrap();
        assert!(!has_native_audio(&output));
    }

    #[test]
    fn midi_expression_changes_a_held_note_inside_the_render_block() {
        let (mut expressive, track) = native_synth_project(0.0, 1.0);
        let neutral = expressive.clone();
        expressive.find_track_mut(track).unwrap().clips[0].midi_controls = vec![
            MidiControlPoint { beat: 96.0 / 24_000.0, control: MidiControl::PitchBend(16383) },
            MidiControlPoint { beat: 160.0 / 24_000.0, control: MidiControl::Modulation(100) },
        ];
        let mut actual = Renderer::new(expressive, Path::new("."), 48_000).unwrap();
        let mut reference = Renderer::new(neutral, Path::new("."), 48_000).unwrap();
        actual.play();
        reference.play();
        let mut held = [[0.0; 2]; 256];
        let mut plain = held;
        actual.render(&[], &mut held).unwrap();
        reference.render(&[], &mut plain).unwrap();
        assert_eq!(&held[..96], &plain[..96]);
        assert_ne!(&held[100..], &plain[100..]);
        assert_eq!(actual.tracks[0].synth.as_ref().unwrap().active_voice_count(), 1);
        actual.seek(0.5);
        actual.render(&[], &mut held).unwrap();
        assert_eq!(actual.tracks[0].sequenced_controls, [
            MidiControl::PitchBend(16383), MidiControl::Modulation(100), MidiControl::Sustain(0)
        ]);
        assert!(has_native_audio(&held), "seek chases the note and both controllers");
        actual.seek(1.1);
        actual.render(&[], &mut held).unwrap();
        assert_eq!(actual.tracks[0].sequenced_controls, MidiControl::NEUTRAL);
    }

    #[test]
    fn native_synth_unrelated_edit_preserves_voices_and_queued_live_note_off() {
        let (project, id) = native_synth_project(0.0, 4.0);
        let mut actual = Renderer::new(project.clone(), Path::new("."), 48_000).unwrap();
        let mut reference = Renderer::new(project.clone(), Path::new("."), 48_000).unwrap();
        actual.play();
        reference.play();
        actual.queue_live_note(id, 72, 0.6, true);
        reference.queue_live_note(id, 72, 0.6, true);
        let mut a = [[0.0; 2]; 1_024];
        let mut b = a;
        actual.render(&[], &mut a).unwrap();
        reference.render(&[], &mut b).unwrap();
        assert_eq!(a, b);
        actual.queue_live_note(id, 72, 0.0, false);
        reference.queue_live_note(id, 72, 0.0, false);
        let mut edited = project;
        edited.name = "An unrelated rename".into();
        actual.set_project(edited, Path::new(".")).unwrap();
        actual.render(&[], &mut a).unwrap();
        reference.render(&[], &mut b).unwrap();
        assert_eq!(a, b, "Project rename must not reset or retrigger voices");
    }

    #[test]
    fn native_synth_invalid_update_preserves_runtime_and_unsupported_rate_is_explicit() {
        let (project, id) = native_synth_project(0.0, 4.0);
        assert!(Renderer::new(project.clone(), Path::new("."), 1_000).is_err());
        let mut actual = Renderer::new(project.clone(), Path::new("."), 48_000).unwrap();
        let mut reference = Renderer::new(project.clone(), Path::new("."), 48_000).unwrap();
        actual.play();
        reference.play();
        let mut a = [[0.0; 2]; 1_024];
        let mut b = a;
        actual.render(&[], &mut a).unwrap();
        reference.render(&[], &mut b).unwrap();
        assert_eq!(a, b);
        let mut invalid = project;
        let Some(NativeInstrument::Synth(settings)) =
            &mut invalid.find_track_mut(id).unwrap().native_instrument
        else {
            panic!("Synth fixture");
        };
        settings.amp.release_ms = f32::NAN;
        assert!(actual.set_project(invalid, Path::new(".")).is_err());
        actual.render(&[], &mut a).unwrap();
        reference.render(&[], &mut b).unwrap();
        assert_eq!(a, b, "Invalid settings must preserve the sounding source");
    }

    #[test]
    fn native_synth_clip_edit_and_midi_capture_release_only_sequence_voices() {
        let (mut project, id) = native_synth_project(0.0, 20.0);
        let mut renderer = Renderer::new(project.clone(), Path::new("."), 48_000).unwrap();
        renderer.play();
        renderer.queue_live_note(id, 60, 0.8, true);
        let mut output = [[0.0; 2]; 1_024];
        renderer.render(&[], &mut output).unwrap();
        assert_eq!(
            renderer.tracks[0]
                .synth
                .as_ref()
                .unwrap()
                .active_voice_count(),
            2
        );
        renderer.tracks[0].control_change(64, 127);
        renderer.set_midi_recording_tracks(HashSet::from([id]));
        // Even a sequence voice at the same pitch has a distinct identity.
        for _ in 0..16 {
            renderer.render(&[], &mut output).unwrap();
        }
        assert!(has_native_audio(&output));
        assert_eq!(
            renderer.tracks[0]
                .synth
                .as_ref()
                .unwrap()
                .active_voice_count(),
            1
        );
        renderer.set_midi_recording_tracks(HashSet::new());
        renderer.render(&[], &mut output).unwrap();
        assert_eq!(
            renderer.tracks[0]
                .synth
                .as_ref()
                .unwrap()
                .active_voice_count(),
            2
        );
        project.find_track_mut(id).unwrap().clips.clear();
        renderer.set_project(project, Path::new(".")).unwrap();
        for _ in 0..16 {
            renderer.render(&[], &mut output).unwrap();
        }
        assert!(
            has_native_audio(&output),
            "Clip edit must preserve live input"
        );
        assert_eq!(
            renderer.tracks[0]
                .synth
                .as_ref()
                .unwrap()
                .active_voice_count(),
            1
        );
        renderer.queue_live_note(id, 60, 0.0, false);
        renderer.render(&[], &mut output).unwrap();
        assert_eq!(
            renderer.tracks[0]
                .synth
                .as_ref()
                .unwrap()
                .active_voice_count(),
            1,
            "Held pedal must still retain the live voice"
        );
        renderer.tracks[0].control_change(64, 0);
        for _ in 0..16 {
            renderer.render(&[], &mut output).unwrap();
        }
        assert_eq!(
            renderer.tracks[0]
                .synth
                .as_ref()
                .unwrap()
                .active_voice_count(),
            0
        );
        assert!(
            !has_native_audio(&output),
            "Live note-off must survive source edits"
        );
    }

    #[test]
    fn native_synth_export_and_freeze_preserve_source_and_apply_effects_once() {
        let directory = tempfile::tempdir().unwrap();
        let (mut project, id) = native_synth_project(0.0, 0.5);
        project
            .find_track_mut(id)
            .unwrap()
            .effects
            .push(effect(EffectSettings::Gain { gain_db: 6.0 }));
        project
            .master_effects
            .push(effect(EffectSettings::Gain { gain_db: -6.0 }));
        let source = serde_json::to_vec(&project).unwrap();
        let destination = directory.path().join("native-synth-export.wav");
        export_wav(&project, directory.path(), &destination, 48_000).unwrap();
        let exported = load_wave(&destination).unwrap();
        assert!(has_native_audio(&exported.samples));
        assert_eq!(serde_json::to_vec(&project).unwrap(), source);
        let cache_path = directory.path().join("native-synth-cache.wav");
        render_track_cache(&project, directory.path(), &cache_path, 48_000).unwrap();
        let wave = load_wave(&cache_path).unwrap();
        assert!(has_native_audio(&wave.samples));
        let mut live = Renderer::new(project.clone(), directory.path(), 48_000).unwrap();
        live.play();
        let signature = project.render_signature(&project.tracks[0]);
        project.tracks[0].render_cache = Some(crate::model::TrackRenderCache {
            path: cache_path.to_string_lossy().into_owned(),
            signature,
            length_beats: project.beat_at_seconds(wave.duration_seconds()),
            storage: crate::cache::CacheStorage::Persistent,
        });
        let mut cached = Renderer::new(project, directory.path(), 48_000).unwrap();
        assert!(cached.tracks[0].frozen);
        assert!(cached.tracks[0].synth.is_none());
        cached.play();
        let mut expected = [[0.0; 2]; 4_096];
        let mut actual = expected;
        live.render(&[], &mut expected).unwrap();
        cached.render(&[], &mut actual).unwrap();
        for (a, b) in actual.iter().flatten().zip(expected.iter().flatten()) {
            assert!((a - b).abs() < 1e-6, "Frozen and live mix must match");
        }
    }

    #[test]
    fn native_synth_long_release_is_preserved_in_wav_export() {
        let directory = tempfile::tempdir().unwrap();
        let (mut project, id) = native_synth_project(0.0, 0.5);
        let Some(NativeInstrument::Synth(settings)) =
            &mut project.find_track_mut(id).unwrap().native_instrument
        else {
            panic!("Synth fixture");
        };
        settings.amp.release_ms = 3_000.0;
        let destination = directory.path().join("native-long-release.wav");
        export_wav(&project, directory.path(), &destination, 48_000).unwrap();
        let wave = load_wave(destination).unwrap();
        assert!(wave.duration_seconds() >= 3.25);
        assert!(
            has_native_audio(&wave.samples[120_000..121_024]),
            "Release must extend beyond the ordinary two-second tail"
        );
    }

    fn effect(settings: EffectSettings) -> AudioEffect {
        let mut effect = AudioEffect::new(settings.kind());
        effect.settings = settings;
        effect
    }

    fn monitored_effect_project() -> Project {
        let mut project = Project::new();
        let id = project.add_track(TrackKind::Audio);
        let track = project.find_track_mut(id).unwrap();
        track.armed = true;
        track.monitor = true;
        track.audio_input = Some(AudioInputSource::Stereo);
        project
    }

    fn effect_wave_fixture(directory: &Path, rate: u32, samples: &[[f32; 2]]) -> Project {
        let source = directory.join("fx-source.wav");
        let mut writer = hound::WavWriter::create(
            &source,
            hound::WavSpec {
                channels: 2,
                sample_rate: rate,
                bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float,
            },
        )
        .unwrap();
        for frame in samples {
            for sample in frame {
                writer.write_sample(*sample).unwrap();
            }
        }
        writer.finalize().unwrap();
        let mut project = Project::new();
        let id = project.add_track(TrackKind::Audio);
        project.add_recorded_audio(source, id, 0.0, None).unwrap();
        project
    }

    #[test]
    fn clip_gain_and_overlap_fades_render_through_split_and_reopen() {
        let directory = tempfile::tempdir().unwrap();
        let rate = 8_000;
        let mut project = effect_wave_fixture(directory.path(), rate, &vec![[0.5; 2]; 16_000]);
        let first = project.tracks[0].clips[0].id;
        let second = project.duplicate_clip(first).unwrap();
        project.find_clip_mut(second).unwrap().start_beat = 3.0;
        for id in [first, second] {
            project.find_clip_mut(id).unwrap().audio_edit.gain_db = -6.0206;
        }
        project.crossfade_audio_clip(second).unwrap();
        let render = |project: &Project| {
            mix_stream_fixture(project, directory.path(), [0.0, 6.0], rate)
                .remove(&None).unwrap()
        };
        let before = render(&project);
        assert!(before.iter().all(|frame| (frame[0] - 0.25).abs() < 1e-6));
        project.split_clip(second, 3.5).unwrap();
        let bytes = serde_json::to_vec(&project).unwrap();
        let reopened: Project = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(before, render(&reopened));
    }

    #[test]
    fn effect_knob_automation_renders_delay_feedback_and_bypasses_to_the_authored_value() {
        use crate::automation::{AutomationCurve, AutomationLane, AutomationTarget, EffectParameter};
        use crate::effects::EffectSettings;
        let directory = tempfile::tempdir().unwrap();
        let rate = 8_000;
        let mut input = vec![[0.0; 2]; rate as usize];
        input[0] = [0.5; 2];
        let mut project = effect_wave_fixture(directory.path(), rate, &input);
        let source = project.tracks[0].id;
        let bus = crate::routing::add_bus(&mut project, "Guitar delay").unwrap();
        crate::routing::set_track_output(&mut project, source, crate::routing::RoutingDestination::Bus(bus)).unwrap();
        let delay = effect(EffectSettings::Delay {
            time_ms: 100.0, feedback: 0.0, mix: 1.0, repeats_low_pass_hz: None,
        });
        let mut lane = AutomationLane::new(AutomationTarget::FxParameter {
            effect: delay.id, parameter: EffectParameter::DelayFeedback,
        });
        lane.insert_or_update_point(0.0, 0.0, AutomationCurve::Step, None);
        lane.insert_or_update_point(0.18, 0.75, AutomationCurve::Step, None);
        let channel = project.routing.find_bus_mut(bus).unwrap();
        channel.effects.push(delay);
        channel.automation.push(lane);
        let render = |project: &Project| mix_stream_fixture(project, directory.path(), [0.0, 1.0], rate).remove(&None).unwrap();
        let automated = render(&project);
        project.routing.find_bus_mut(bus).unwrap().automation[0].bypassed = true;
        let authored = render(&project);
        assert!((automated[800][0] - authored[800][0]).abs() < 1e-6);
        assert!(automated[1600][0] > 0.37 && authored[1600][0].abs() < 1e-8);
    }

    #[test]
    fn export_selection_preserves_preroll_and_renders_only_the_requested_tail() {
        use crate::export::{ExportOptions, ExportSelection, RenderQuality};
        let directory = tempfile::tempdir().unwrap();
        let rate = 8_000;
        let mut input = vec![[0.0; 2]; rate as usize];
        for (frame, value) in [(800, 0.4), (3000, -0.6), (4400, 0.8)] {
            input[frame] = [value; 2];
        }
        let mut project = effect_wave_fixture(directory.path(), rate, &input);
        project.tracks[0].effects.push(effect(EffectSettings::Delay {
            time_ms: 100.0, feedback: 0.0, mix: 1.0, repeats_low_pass_hz: None,
        }));
        let render = |file: &str, options| {
            let path = directory.path().join(file);
            render_delivery_wav(
                &project, directory.path(), &path, options, true, &AtomicBool::new(false),
            ).unwrap();
            load_wave(path).unwrap().samples
        };
        for quality in [RenderQuality::Draft, RenderQuality::HighQuality] {
            let options = ExportOptions { sample_rate: rate, quality, ..Default::default() };
            let full = render("full.wav", options);
            let selection = ExportSelection { range: [0.3, 0.8], include_tail: false };
            let selected = render("selection.wav", ExportOptions { selection: Some(selection), ..options });
            assert_eq!(selected, full[1200..3200]);
            assert!(selected[400][0] > 0.1);
            let with_tail = render("tail.wav", ExportOptions {
                selection: Some(ExportSelection { include_tail: true, ..selection }),
                ..options
            });
            assert!(with_tail[2600][0] < -0.2);
            assert!(with_tail[3600..].iter().flatten().all(|sample| sample.abs() < 1e-6));
        }
    }

    fn mix_stream_fixture(
        project: &Project,
        directory: &Path,
        range: [f64; 2],
        rate: u32,
    ) -> HashMap<Option<Uuid>, Vec<[f32; 2]>> {
        let mut streams = HashMap::<Option<Uuid>, Vec<[f32; 2]>>::new();
        analyze_mix_audio(
            project,
            directory,
            range,
            rate,
            &AtomicBool::new(false),
            |track, offset, frames| {
                let stream = streams.entry(track).or_default();
                assert_eq!(offset, stream.len() as u64);
                stream.extend_from_slice(frames);
            },
        )
        .unwrap();
        streams
    }

    #[test]
    fn mix_analysis_preserves_unclipped_post_effect_fader_pan_and_sources() {
        let directory = tempfile::tempdir().unwrap();
        let rate = 8_000;
        let mut project = effect_wave_fixture(directory.path(), rate, &vec![[0.75, -0.5]; 8_000]);
        let id = project.tracks[0].id;
        let track = &mut project.tracks[0];
        track
            .effects
            .push(effect(EffectSettings::Gain { gain_db: -6.020_6 }));
        track.gain = 4.0;
        track.pan = -0.25;
        track.armed = true;
        track.monitor = true;
        project.master_gain = 2.0;
        let model = serde_json::to_value(&project).unwrap();
        let source_path = directory.path().join("fx-source.wav");
        let original = std::fs::read(&source_path).unwrap();
        let streams = mix_stream_fixture(&project, directory.path(), [0.0, 0.1], rate);
        assert_eq!(streams[&None].len(), 400);
        for frame in &streams[&Some(id)] {
            assert!((frame[0] - 1.5).abs() < 1e-5);
            assert!((frame[1] + 0.75).abs() < 1e-5);
        }
        for frame in &streams[&None] {
            assert!((frame[0] - 3.0).abs() < 1e-5);
            assert!((frame[1] + 1.5).abs() < 1e-5);
        }
        assert_eq!(serde_json::to_value(&project).unwrap(), model);
        assert_eq!(std::fs::read(source_path).unwrap(), original);
    }

    #[test]
    fn mix_analysis_obeys_solo_mute_and_omits_inaudible_stems() {
        let directory = tempfile::tempdir().unwrap();
        let rate = 8_000;
        let mut project = effect_wave_fixture(directory.path(), rate, &vec![[0.2, 0.4]; 8_000]);
        let first = project.tracks[0].id;
        let second = project.add_track(TrackKind::Audio);
        project
            .add_recorded_audio(directory.path().join("fx-source.wav"), second, 0.0, None)
            .unwrap();
        project.find_track_mut(second).unwrap().muted = true;
        let streams = mix_stream_fixture(&project, directory.path(), [0.0, 0.1], rate);
        assert_eq!(streams.len(), 2);
        assert!(streams.contains_key(&Some(first)));
        assert!(!streams.contains_key(&Some(second)));
        let track = project.find_track_mut(second).unwrap();
        track.muted = false;
        track.solo = true;
        track.gain = 2.0;
        let streams = mix_stream_fixture(&project, directory.path(), [0.0, 0.1], rate);
        assert_eq!(streams.len(), 2);
        assert!(!streams.contains_key(&Some(first)));
        assert_eq!(streams[&Some(second)], streams[&None]);
        assert!((streams[&None][200][0] - 0.4).abs() < 1e-5);
    }

    #[test]
    fn mix_analysis_partial_range_retains_fx_prehistory_and_tempo_chunk_alignment() {
        let directory = tempfile::tempdir().unwrap();
        let rate = 8_000;
        let mut samples = vec![[0.0; 2]; 8_000];
        samples[80] = [0.8, -0.3];
        let mut project = effect_wave_fixture(directory.path(), rate, &samples);
        let id = project.tracks[0].id;
        project.tracks[0]
            .effects
            .push(effect(EffectSettings::Delay {
                time_ms: 100.0,
                feedback: 0.0,
                mix: 1.0,
                repeats_low_pass_hz: None,
            }));
        project.tempo_map.push(crate::tempo::TempoPoint::new(
            0.25,
            90.0,
            crate::tempo::TempoCurve::Step,
        ));
        let streams = mix_stream_fixture(&project, directory.path(), [0.2, 0.4], rate);
        assert_eq!(streams[&Some(id)], streams[&None]);
        assert!(
            streams[&Some(id)][80][0] > 0.79,
            "Delayed pre-range impulse was lost"
        );
        let mut reference = Renderer::new(project.clone(), directory.path(), rate).unwrap();
        reference.limit_output = false;
        reference.play();
        let start = (project.seconds_at_beat(0.2) * f64::from(rate)).ceil() as usize;
        let end = (project.seconds_at_beat(0.4) * f64::from(rate)).ceil() as usize;
        let mut expected = vec![[0.0; 2]; end];
        for block in expected.chunks_mut(BLOCK) {
            reference.render(&[], block).unwrap();
        }
        assert_eq!(streams[&None], expected[start..]);
    }

    #[test]
    fn mix_analysis_aligns_stems_with_declared_master_latency() {
        let directory = tempfile::tempdir().unwrap();
        let rate = 8_000;
        let samples: Vec<_> = (0..8_000)
            .map(|i| {
                let sample = (i as f32 * 0.13).sin() * 0.3;
                [sample, -sample * 0.6]
            })
            .collect();
        let mut project = effect_wave_fixture(directory.path(), rate, &samples);
        let id = project.tracks[0].id;
        project
            .master_effects
            .push(effect(EffectSettings::PitchShift {
                quality: crate::effects::PitchQuality::Quick,
                semitones: 3.0,
                cents: 0.0,
                tone_preserve: 0.0,
                transient_protect: 0.0,
                output_db: 0.0,
                mix: 1.0,
            }));
        let streams = mix_stream_fixture(&project, directory.path(), [0.2, 0.4], rate);
        let mut reference = Renderer::new(project.clone(), directory.path(), rate).unwrap();
        reference.limit_output = false;
        reference.play();
        let latency = reference.max_latency;
        assert!(latency > 0);
        let mut expected = vec![[0.0; 2]; 1_600 + latency];
        for block in expected.chunks_mut(BLOCK) {
            reference.render(&[], block).unwrap();
        }
        assert_eq!(streams[&None], expected[800 + latency..]);
        for (actual, expected) in streams[&Some(id)].iter().zip(&samples[800..1_600]) {
            assert!((actual[0] - expected[0]).abs() < 1e-5);
            assert!((actual[1] - expected[1]).abs() < 1e-5);
        }
    }

    #[test]
    fn mix_analysis_cancel_bounds_and_missing_sources_are_explicit() {
        let (project, _) = native_synth_project(0.0, 1.0);
        let token = AtomicBool::new(true);
        let mut called = false;
        let cancelled = analyze_mix_audio(
            &project,
            Path::new("."),
            [0.0, 0.1],
            8_000,
            &token,
            |_, _, _| called = true,
        );
        assert!(cancelled.unwrap_err().contains("cancelled"));
        assert!(!called);
        token.store(false, Ordering::Relaxed);
        let mut calls = 0;
        let cancelled = analyze_mix_audio(
            &project,
            Path::new("."),
            [0.0, 0.1],
            8_000,
            &token,
            |_, _, _| {
                calls += 1;
                token.store(true, Ordering::Relaxed);
            },
        );
        assert!(cancelled.unwrap_err().contains("cancelled"));
        assert_eq!(calls, 1);
        token.store(false, Ordering::Relaxed);
        assert!(
            analyze_mix_audio(
                &project,
                Path::new("."),
                [0.0, 242.0],
                8_000,
                &token,
                |_, _, _| {}
            )
            .is_err()
        );
        assert!(
            analyze_mix_audio(
                &project,
                Path::new("."),
                [2_400.0, 2_402.0],
                8_000,
                &token,
                |_, _, _| {}
            )
            .is_err()
        );
        let directory = tempfile::tempdir().unwrap();
        let mut project = effect_wave_fixture(directory.path(), 8_000, &vec![[0.1; 2]; 8_000]);
        if let ClipContent::Audio { path, .. } = &mut project.tracks[0].clips[0].content {
            *path = "missing.wav".into();
        }
        assert!(
            analyze_mix_audio(
                &project,
                directory.path(),
                [0.0, 0.1],
                8_000,
                &token,
                |_, _, _| {}
            )
            .unwrap_err()
            .contains("Cannot read WAV")
        );
    }

    #[test]
    fn mix_analysis_reports_invalid_master_before_playback_sanitization() {
        let directory = tempfile::tempdir().unwrap();
        let mut project =
            effect_wave_fixture(directory.path(), 8_000, &vec![[f32::MAX * 0.25; 2]; 8_000]);
        project.master_gain = 16.0;
        let mut callbacks = 0;
        let error = analyze_mix_audio(
            &project,
            directory.path(),
            [0.0, 0.1],
            8_000,
            &AtomicBool::new(false),
            |_, _, _| callbacks += 1,
        )
        .unwrap_err();
        assert!(error.contains("Master processing produced non-finite"));
        assert_eq!(callbacks, 0);
    }

    #[test]
    fn mix_analysis_native_and_frozen_sources_match_without_rewriting_cache() {
        let directory = tempfile::tempdir().unwrap();
        let (mut project, id) = native_synth_project(0.0, 0.25);
        project.tracks[0].gain = 0.7;
        project.tracks[0].pan = 0.2;
        project.tracks[0]
            .effects
            .push(effect(EffectSettings::Gain { gain_db: 3.0 }));
        let original = mix_stream_fixture(&project, directory.path(), [0.0, 0.1], 8_000);
        let cache_path = directory.path().join("native-analysis-cache.wav");
        render_track_cache(&project, directory.path(), &cache_path, 8_000).unwrap();
        let cache_bytes = std::fs::read(&cache_path).unwrap();
        let wave = load_wave(&cache_path).unwrap();
        let signature = project.render_signature(&project.tracks[0]);
        project.tracks[0].render_cache = Some(crate::model::TrackRenderCache {
            path: cache_path.to_string_lossy().into_owned(),
            signature,
            length_beats: wave.duration_seconds() * project.bpm / 60.0,
            storage: crate::cache::CacheStorage::Persistent,
        });
        let frozen = mix_stream_fixture(&project, directory.path(), [0.0, 0.1], 8_000);
        assert!(has_native_audio(&original[&None]));
        for key in [Some(id), None] {
            assert_eq!(original[&key].len(), frozen[&key].len());
            for (actual, expected) in frozen[&key].iter().zip(&original[&key]) {
                assert!((actual[0] - expected[0]).abs() < 1e-5);
                assert!((actual[1] - expected[1]).abs() < 1e-5);
            }
        }
        assert_eq!(std::fs::read(cache_path).unwrap(), cache_bytes);
    }

    #[test]
    fn isolated_raw_preview_does_not_inherit_muted_instrument_latency() {
        // A short WAV remains audible even when the song contains a much
        // slower muted VST; a selected VST keeps only its intrinsic latency.
        let raw = [(false, 0), (true, 1_024), (true, 2_048)];
        assert_eq!(graph_latency(raw.into_iter(), true), 0);
        assert_eq!(graph_latency(raw.into_iter(), false), 2_048);
        let midi = [(true, 0), (false, 256), (true, 2_048)];
        assert_eq!(graph_latency(midi.into_iter(), true), 256);
    }

    #[test]
    fn guitar_latency_aligns_clean_and_partial_drive_layers_before_master_processing() {
        let directory = tempfile::tempdir().unwrap();
        let rate = 48_000;
        let samples: Vec<_> = (0..2048)
            .map(|index| {
                let time = index as f32 / rate as f32;
                let low = (std::f32::consts::TAU * 110.0 * time).sin() * 0.12;
                let pick = (std::f32::consts::TAU * 2100.0 * time).sin() * 0.04;
                [low + pick, low * 0.6 - pick]
            })
            .collect();
        let mut project = effect_wave_fixture(directory.path(), rate, &samples);
        let drive = effect(EffectSettings::Overdrive {
            drive_db: 9.0,
            tone_hz: 8800.0,
            bite: 0.4,
            output_db: -3.0,
            mix: 0.5,
        });
        project.tracks[0].effects.push(drive.clone());
        project.tracks[0].gain = 0.25;
        let clips = project.tracks[0].clips.clone();
        let clean_id = project.add_track(TrackKind::Audio);
        let clean = project.find_track_mut(clean_id).unwrap();
        clean.gain = 0.25;
        clean.clips = clips;
        for clip in &mut clean.clips {
            clip.id = Uuid::new_v4();
        }
        project.master_gain = 0.8;
        project.master_effects.push(effect(EffectSettings::Fuzz {
            drive_db: 5.0,
            tone_hz: 6500.0,
            bias: 0.0,
            sag: 0.15,
            output_db: -6.0,
            mix: 0.35,
        }));
        let mut expected = samples.clone();
        let mut drive_chain = EffectChain::new(rate);
        drive_chain.update(&[drive]);
        drive_chain.process(&mut expected);
        for (index, frame) in expected.iter_mut().enumerate() {
            let clean = index
                .checked_sub(16)
                .map_or([0.0; 2], |source| samples[source]);
            for channel in 0..2 {
                frame[channel] = (frame[channel] + clean[channel]) * 0.25 * 0.8;
            }
        }
        let mut master = EffectChain::new(rate);
        master.update(&project.master_effects);
        master.process(&mut expected);
        let mut renderer = Renderer::new(project.clone(), directory.path(), rate).unwrap();
        assert_eq!(renderer.max_latency, 32);
        assert!(renderer.tracks[0].delay.is_empty());
        assert_eq!(renderer.tracks[1].delay.len(), 16);
        renderer.play();
        let mut actual = vec![[0.0; 2]; samples.len()];
        for block in actual.chunks_mut(137) {
            renderer.render(&[], block).unwrap();
        }
        for (actual, expected) in actual.iter().flatten().zip(expected.iter().flatten()) {
            assert!((actual - expected).abs() < 1e-6);
        }
        project.tracks[0].effects[0].enabled = false;
        renderer.set_project(project, directory.path()).unwrap();
        assert_eq!(renderer.max_latency, 16);
        assert!(renderer.tracks.iter().all(|track| track.delay.is_empty()));
    }

    #[test]
    fn guitar_master_latency_is_trimmed_from_export_and_drained_after_isolated_preview() {
        let directory = tempfile::tempdir().unwrap();
        let rate = 48_000;
        let samples: Vec<_> = (0..64)
            .map(|index| {
                let signal =
                    (std::f32::consts::TAU * 3000.0 * index as f32 / rate as f32).cos() * 0.1;
                [signal, signal * -0.5]
            })
            .collect();
        let mut project = effect_wave_fixture(directory.path(), rate, &samples);
        let muted_id = project.add_track(TrackKind::Audio);
        let muted = project.find_track_mut(muted_id).unwrap();
        muted.muted = true;
        for _ in 0..2 {
            muted.effects.push(effect(EffectSettings::new(
                crate::effects::EffectKind::Overdrive,
            )));
        }
        project
            .master_effects
            .push(effect(EffectSettings::SuperThin {
                low_cut_hz: 700.0,
                high_cut_hz: 8500.0,
                focus_hz: 2200.0,
                resonance: 0.9,
                edge: 0.2,
                output_db: -3.0,
                mix: 0.5,
            }));
        let mut playback = Renderer::new(project.clone(), directory.path(), rate).unwrap();
        assert_eq!(playback.max_latency, 48);
        assert_eq!(playback.tracks[0].delay.len(), 32);
        playback.play();
        let mut played = vec![[0.0; 2]; samples.len() + 48];
        playback.render(&[], &mut played).unwrap();
        let destination = directory.path().join("master-latency.wav");
        export_wav(&project, directory.path(), &destination, rate).unwrap();
        let exported = load_wave(&destination).unwrap();
        for (actual, expected) in exported
            .samples
            .iter()
            .take(samples.len())
            .flatten()
            .zip(played[48..].iter().flatten())
        {
            assert!((actual - expected).abs() < 2e-6);
        }
        let mut preview = Renderer::new(project.clone(), directory.path(), rate).unwrap();
        let request = Uuid::new_v4();
        let end = samples.len() as f64 * 2.0 / rate as f64;
        preview.start_preview(request, 0.0, end).unwrap();
        let mut actual = vec![[0.0; 2]; samples.len() + 16];
        preview.render(&[], &mut actual[..samples.len()]).unwrap();
        assert_eq!(preview.max_latency, 16);
        assert!(preview.tracks[0].delay.is_empty());
        assert_eq!(preview.preview_drain, Some((request, 16)));
        assert!(preview.preview_complete.is_none());
        let last = actual.len() - 1;
        preview
            .render(&[], &mut actual[samples.len()..last])
            .unwrap();
        assert_eq!(preview.preview_drain, Some((request, 1)));
        assert!(preview.preview_complete.is_none());
        preview.render(&[], &mut actual[last..]).unwrap();
        assert_eq!(preview.preview_complete, Some(request));
        let mut expected = samples;
        expected.resize(actual.len(), [0.0; 2]);
        let mut master = EffectChain::new(rate);
        master.update(&project.master_effects);
        master.process(&mut expected);
        for (actual, expected) in actual.iter().flatten().zip(expected.iter().flatten()) {
            assert!((actual - expected).abs() < 1e-6);
        }
        let mut held = [[1.0; 2]; 64];
        preview.render(&[], &mut held).unwrap();
        assert_eq!(held, [[0.0; 2]; 64]);
    }

    #[test]
    fn idea_preview_stops_inside_render_block_and_holds_silence_without_ui_polling() {
        let directory = tempfile::tempdir().unwrap();
        let mut project =
            effect_wave_fixture(directory.path(), 1_000, &vec![[0.25, -0.125]; 1_000]);
        project.master_effects = vec![effect(crate::effects::EffectSettings::Delay {
            time_ms: 20.0,
            feedback: 0.8,
            mix: 0.5,
            repeats_low_pass_hz: None,
        })];
        let mut renderer = Renderer::new(project, directory.path(), 1_000).unwrap();
        let request = Uuid::new_v4();
        renderer.start_preview(request, 0.0, 0.3).unwrap(); // 150 samples at 120 BPM.
        let mut output = [[0.0; 2]; 512];
        renderer.render(&[], &mut output).unwrap();
        assert!(output[..150].iter().all(|frame| frame[0] > 0.05));
        assert!(output[150..].iter().all(|frame| *frame == [0.0; 2]));
        assert_eq!(renderer.preview_complete, Some(request));
        assert!(!renderer.playing);
        assert_eq!(renderer.position, 0.3);
        renderer.render(&[], &mut output).unwrap();
        assert!(output.iter().all(|frame| *frame == [0.0; 2]));
        assert!(renderer.preview_complete.is_none());
    }

    #[test]
    fn idea_preview_worker_finishes_at_endpoint_without_a_ui_stop_command() {
        let directory = tempfile::tempdir().unwrap();
        let project = effect_wave_fixture(directory.path(), 1_000, &vec![[0.25, -0.125]; 1_000]);
        let shared = Arc::new(Shared::default());
        shared.running.store(true, Ordering::Relaxed);
        let (commands, receiver) = unbounded();
        let (events, event_receiver) = unbounded();
        let (mut producer, mut consumer) = RingBuffer::new(BLOCK * 8);
        let (_capture, input) = RingBuffer::new(BLOCK);
        let worker_shared = shared.clone();
        let worker = thread::spawn(move || {
            render_worker(receiver, events, worker_shared, &mut producer, input, 1_000)
        });
        let request = Uuid::new_v4();
        commands
            .send(Command::Preview {
                request,
                project,
                directory: directory.path().to_owned(),
                start: 0.0,
                end: 0.3,
            })
            .unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        let mut frames = Vec::new();
        let mut finished = None;
        while std::time::Instant::now() < deadline && finished.is_none() {
            while let Ok(frame) = consumer.pop() {
                frames.push(frame);
            }
            for event in event_receiver.try_iter() {
                match event {
                    EngineEvent::PreviewFinished { request } => finished = Some(request),
                    EngineEvent::Message(error) => panic!("{error}"),
                    _ => {}
                }
            }
            thread::sleep(Duration::from_millis(1));
        }
        commands.send(Command::Shutdown).unwrap();
        assert!(finish_worker(worker, Duration::from_secs(1)));
        assert_eq!(finished, Some(request));
        let first_sound = frames.iter().position(|frame| frame[0] > 0.1).unwrap();
        assert!(
            frames[first_sound..first_sound + 150]
                .iter()
                .all(|frame| frame[0] > 0.1)
        );
        assert!(
            frames[first_sound + 150..]
                .iter()
                .all(|frame| *frame == [0.0; 2])
        );
        assert!(!shared.playing.load(Ordering::Relaxed));
        assert_eq!(f64::from_bits(shared.position.load(Ordering::Relaxed)), 0.3);
    }

    #[test]
    fn native_effect_graph_obeys_pre_fader_track_and_post_gain_master_order() {
        let mut project = monitored_effect_project();
        project.master_gain = 0.4;
        let track = &mut project.tracks[0];
        track.gain = 0.3;
        track.pan = 0.25;
        track.effects = vec![
            effect(EffectSettings::Gain { gain_db: -6.0 }),
            effect(EffectSettings::Saturation {
                drive_db: 18.0,
                mix: 1.0,
            }),
        ];
        project.master_effects = vec![
            effect(EffectSettings::Gain { gain_db: 6.0 }),
            effect(EffectSettings::Limiter {
                ceiling_db: -12.0,
                release_ms: 80.0,
                true_peak: false,
            }),
        ];
        let input = [[0.7, -0.3]; BLOCK];
        let mut expected = input;
        let mut track_chain = EffectChain::new(48_000);
        track_chain.update(&project.tracks[0].effects);
        track_chain.process(&mut expected);
        for frame in &mut expected {
            frame[0] *= 0.3 * 0.75 * 0.4;
            frame[1] *= 0.3 * 0.4;
        }
        let mut master_chain = EffectChain::new(48_000);
        master_chain.update(&project.master_effects);
        master_chain.process(&mut expected);
        let mut actual = [[0.0; 2]; BLOCK];
        Renderer::new(project, Path::new("."), 48_000)
            .unwrap()
            .render(&input, &mut actual)
            .unwrap();
        for (actual, expected) in actual.iter().flatten().zip(expected.iter().flatten()) {
            assert!((actual - expected).abs() < 1e-6);
        }
    }

    #[test]
    fn reordering_effects_changes_audio_and_bypassing_restores_the_source() {
        let mut project = monitored_effect_project();
        project.tracks[0].effects = vec![
            effect(EffectSettings::Gain { gain_db: -18.0 }),
            effect(EffectSettings::Saturation {
                drive_db: 18.0,
                mix: 1.0,
            }),
        ];
        let input = [[0.8, -0.4]; BLOCK];
        let mut renderer = Renderer::new(project.clone(), Path::new("."), 48_000).unwrap();
        let mut before = [[0.0; 2]; BLOCK];
        renderer.render(&input, &mut before).unwrap();
        project.tracks[0].effects.swap(0, 1);
        renderer
            .set_project(project.clone(), Path::new("."))
            .unwrap();
        let mut after = [[0.0; 2]; BLOCK];
        renderer.render(&input, &mut after).unwrap();
        assert!((before[BLOCK - 1][0] - after[BLOCK - 1][0]).abs() > 0.05);
        for effect in &mut project.tracks[0].effects {
            effect.enabled = false;
        }
        renderer.set_project(project, Path::new(".")).unwrap();
        renderer.render(&input, &mut after).unwrap();
        assert_eq!(after, input);
    }

    #[test]
    fn wet_monitor_and_dry_callback_mix_each_source_once_including_master_effects() {
        let mut project = monitored_effect_project();
        project.master_gain = 0.5;
        project.tracks[0].audio_input = Some(AudioInputSource::Mono1);
        let wet = project.add_track(TrackKind::Audio);
        let track = project.find_track_mut(wet).unwrap();
        track.audio_input = Some(AudioInputSource::Mono2);
        track.armed = true;
        track.monitor = true;
        track
            .effects
            .push(effect(EffectSettings::Gain { gain_db: -6.0 }));
        let input = [[0.25, 0.125]; BLOCK];
        for master_fx in [false, true] {
            if master_fx {
                project
                    .master_effects
                    .push(effect(EffectSettings::Gain { gain_db: -6.0 }));
            }
            let mut offline = Renderer::new(project.clone(), Path::new("."), 48_000).unwrap();
            let mut live = Renderer::new(project.clone(), Path::new("."), 48_000).unwrap();
            live.direct_monitoring = true;
            let mut expected = [[0.0; 2]; BLOCK];
            let mut wet_output = [[0.0; 2]; BLOCK];
            offline.render(&input, &mut expected).unwrap();
            live.render(&input, &mut wet_output).unwrap();
            let matrix = direct_monitoring::matrix(&project, AudioInputSource::Stereo);
            for i in 0..BLOCK {
                let mixed = direct_monitoring::mix_matrix(wet_output[i], input[i], matrix);
                for channel in 0..2 {
                    assert!((mixed[channel] - expected[i][channel]).abs() < 1e-6);
                }
            }
            if master_fx {
                assert_eq!(matrix, [[0.0; 2]; 2]);
            }
        }
    }

    #[test]
    fn effect_monitor_receives_capture_while_recorded_mono_wave_remains_dry() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("dry-with-live-effect.wav");
        let mut project = monitored_effect_project();
        let track = &mut project.tracks[0];
        track.audio_input = Some(AudioInputSource::Mono2);
        track
            .effects
            .push(effect(EffectSettings::Gain { gain_db: -6.0 }));
        let id = track.id;
        let shared = Shared::default();
        shared.direct_monitor.store(true, Ordering::Relaxed);
        shared.input_channels.store(2, Ordering::Relaxed);
        let (events, receiver) = unbounded();
        let mut recording = Some(
            start_recording_writers(
                vec![AudioRecordTarget {
                    track_id: id,
                    path: path.clone(),
                    input_source: AudioInputSource::Mono2,
                }],
                0.0,
                1_000,
                CaptureStart::Immediate,
                &shared,
                &events,
            )
            .unwrap(),
        );
        let (mut producer, mut consumer) = RingBuffer::new(512);
        for _ in 0..512 {
            producer
                .push(CapturedFrame {
                    samples: [0.7, 0.125],
                    source_key: 0,
                    at: std::time::Instant::now(),
                })
                .unwrap();
        }
        let mut capture = InputCapture::new(1_000);
        capture.wet_monitoring = direct_monitoring::needs_wet_input(&project);
        capture.drain(&mut consumer, &mut recording, &shared, &events, 1_000);
        assert!(capture.monitor.len() > 0);
        let mut monitored = [[0.0; 2]; BLOCK];
        capture.monitor.render(&mut monitored, 1_000);
        let mut renderer = Renderer::new(project, directory.path(), 1_000).unwrap();
        renderer.direct_monitoring = true;
        let mut wet = [[0.0; 2]; BLOCK];
        renderer.render(&monitored, &mut wet).unwrap();
        assert!(wet.iter().flatten().any(|sample| *sample > 0.01));
        assert!(wet.iter().flatten().all(|sample| *sample < 0.125));
        finish_recording(&mut recording, &shared);
        assert!(matches!(
            receiver.recv_timeout(Duration::from_secs(3)).unwrap(),
            EngineEvent::RecordingComplete { frames: 512, .. }
        ));
        let mut wave = hound::WavReader::open(path).unwrap();
        assert_eq!(wave.spec().channels, 1);
        assert!(wave.samples::<f32>().all(|sample| sample.unwrap() == 0.125));
    }

    #[test]
    fn unrelated_project_edit_preserves_effect_tail_but_seek_clears_it() {
        let mut project = monitored_effect_project();
        project.tracks[0]
            .effects
            .push(effect(EffectSettings::Delay {
                time_ms: 10.0,
                feedback: 0.0,
                mix: 1.0,
                repeats_low_pass_hz: None,
            }));
        let mut renderer = Renderer::new(project.clone(), Path::new("."), 1_000).unwrap();
        renderer.render(&[[0.5; 2]], &mut [[0.0; 2]; 1]).unwrap();
        project.name = "Rename without clearing echo".into();
        renderer.set_project(project, Path::new(".")).unwrap();
        let mut tail = [[0.0; 2]; 20];
        renderer.render(&[], &mut tail).unwrap();
        assert!(tail.iter().flatten().any(|sample| sample.abs() > 0.4));
        renderer.render(&[[0.5; 2]], &mut [[0.0; 2]; 1]).unwrap();
        renderer.seek(0.0);
        renderer.render(&[], &mut tail).unwrap();
        assert!(tail.iter().flatten().all(|sample| *sample == 0.0));
    }

    #[test]
    fn channel_fader_endpoints_are_silence_and_twice_unity() {
        use crate::routing::RoutingDestination;
        let dir = tempfile::tempdir().unwrap();
        let mut project = effect_wave_fixture(dir.path(), 48_000, &[[0.12; 2]; 512]);
        let bus = crate::routing::add_bus(&mut project, "Drum bus").unwrap();
        let track = project.tracks[0].id;
        crate::routing::set_track_output(&mut project, track, RoutingDestination::Bus(bus)).unwrap();
        let render_peak = |session| {
            let mut renderer = Renderer::new(session, dir.path(), 48_000).unwrap();
            renderer.play();
            let mut frames = [[0.0; 2]; BLOCK];
            renderer.render(&[], &mut frames).unwrap();
            frames.iter().flatten().copied().fold(0.0, f32::max)
        };
        let unity = render_peak(project.clone());
        assert!(unity > 0.05);
        for node in [MixerNode::Track(track), MixerNode::Bus(bus), MixerNode::Master] {
            for gain in [0.0, crate::automation::MAX_VOLUME] {
                let mut changed = project.clone();
                match node {
                    MixerNode::Track(_) => changed.tracks[0].gain = gain,
                    MixerNode::Bus(id) => changed.routing.find_bus_mut(id).unwrap().gain = gain,
                    MixerNode::Master => changed.master_gain = gain,
                }
                assert!((render_peak(changed) - unity * gain).abs() < 1e-6);
            }
        }
    }

    #[test]
    fn zero_master_fader_silences_existing_insert_tail() {
        use crate::automation::{AutomationCurve, AutomationLane, AutomationTarget};
        use crate::routing::RoutingDestination;
        let dir = tempfile::tempdir().unwrap();
        for routed in [false, true] {
            let mut project = effect_wave_fixture(dir.path(), 1_000, &[[0.5; 2]; 64]);
            if routed {
                let bus = crate::routing::add_bus(&mut project, "Bus").unwrap();
                let track = project.tracks[0].id;
                crate::routing::set_track_output(&mut project, track, RoutingDestination::Bus(bus)).unwrap();
            }
            project.master_effects.push(effect(EffectSettings::Delay {
                time_ms: 300.0,
                feedback: 0.0,
                mix: 1.0,
                repeats_low_pass_hz: None,
            }));
            let render = |session| {
                let mut renderer = Renderer::new(session, dir.path(), 1_000).unwrap();
                renderer.play();
                let mut frames = [[0.0; 2]; 384];
                renderer.render(&[], &mut frames).unwrap();
                frames
            };
            assert!(render(project.clone())[300][0] > 0.05);
            let mut volume = AutomationLane::new(AutomationTarget::Volume);
            volume.insert_or_update_point(0.0, 1.0, AutomationCurve::Step, None);
            volume.insert_or_update_point(
                project.beat_at_seconds(0.2),
                0.0,
                AutomationCurve::Step,
                None,
            );
            project.master_automation.push(volume);
            assert!(render(project).iter().all(|&frame| frame == [0.0; 2]));
        }
    }

    #[test]
    fn master_gain_automation_enters_the_same_nonlinear_insert_as_the_fader() {
        use crate::automation::{AutomationLane, AutomationTarget};
        let dir = tempfile::tempdir().unwrap();
        for routed in [false, true] {
            let mut project = effect_wave_fixture(dir.path(), 48_000, &[[0.8; 2]; 512]);
            if routed {
                let bus = crate::routing::add_bus(&mut project, "Bus").unwrap();
                let track = project.tracks[0].id;
                crate::routing::set_track_output(&mut project, track, crate::routing::RoutingDestination::Bus(bus)).unwrap();
            }
            project.master_gain = 0.25;
            project.master_effects.push(effect(EffectSettings::Saturation { drive_db: 18.0, mix: 1.0 }));
            let render = |project| {
                let mut renderer = Renderer::new(project, dir.path(), 48_000).unwrap();
                renderer.play();
                let mut block = [[0.0; 2]; BLOCK];
                renderer.render(&[], &mut block).unwrap();
                block
            };
            let expected = render(project.clone());
            let mut lane = AutomationLane::new(AutomationTarget::Volume);
            lane.insert_or_update_point(0.0, 0.25, crate::automation::AutomationCurve::Linear, None);
            project.master_automation.push(lane);
            assert!(expected.iter().any(|v| v[0].abs() > 0.05));
            assert_eq!(expected, render(project));
        }
    }

    #[test]
    fn master_delay_preserves_immediate_count_in_and_metronome_but_delays_music() {
        let directory = tempfile::tempdir().unwrap();
        let mut project = effect_wave_fixture(directory.path(), 1_000, &[[0.5; 2]; 64]);
        project.master_gain = 0.5;
        project.master_effects.push(effect(EffectSettings::Delay {
            time_ms: 300.0,
            feedback: 0.0,
            mix: 1.0,
            repeats_low_pass_hz: None,
        }));
        let mut delayed = Renderer::new(project.clone(), directory.path(), 1_000).unwrap();
        delayed.start_count_in(Uuid::new_v4(), 4.0).unwrap();
        let mut count_in = [[0.0; 2]; BLOCK];
        delayed.render(&[], &mut count_in).unwrap();
        let mut cue_only = Project::new();
        cue_only.master_gain = project.master_gain;
        let mut reference = Renderer::new(cue_only, directory.path(), 1_000).unwrap();
        reference.start_count_in(Uuid::new_v4(), 4.0).unwrap();
        let mut expected = [[0.0; 2]; BLOCK];
        reference.render(&[], &mut expected).unwrap();
        assert_eq!(count_in, expected);
        assert!(
            count_in[..25]
                .iter()
                .flatten()
                .any(|sample| sample.abs() > 0.05)
        );
        assert_eq!(delayed.position, 0.0);

        // Ordinary metronome also stays immediate. Music alone emerges 300 ms
        // later, with no delayed copy of the cue inside the effect buffer.
        delayed.seek(0.0);
        delayed.metronome = true;
        delayed.play();
        let mut musical_output = [[0.0; 2]; 384];
        delayed.render(&[], &mut musical_output).unwrap();
        reference.seek(0.0);
        reference.metronome = true;
        reference.play();
        reference.render(&[], &mut expected).unwrap();
        assert_eq!(&musical_output[..BLOCK], &expected);
        assert!(
            musical_output[25..300]
                .iter()
                .flatten()
                .all(|sample| *sample == 0.0)
        );
        for frame in &musical_output[300..364] {
            assert!((frame[0] - 0.25).abs() < 1e-6);
            assert!((frame[1] - 0.25).abs() < 1e-6);
        }
    }

    #[test]
    fn serial_track_and_master_delays_survive_wav_export_with_bounded_tail() {
        let directory = tempfile::tempdir().unwrap();
        let mut samples = vec![[0.0; 2]; 64];
        samples[0] = [0.5, -0.25];
        let mut project = effect_wave_fixture(directory.path(), 1_000, &samples);
        let delay = || {
            effect(EffectSettings::Delay {
                time_ms: 2_000.0,
                feedback: 0.0,
                mix: 1.0,
                repeats_low_pass_hz: None,
            })
        };
        project.tracks[0].effects.push(delay());
        project.master_effects.push(delay());
        let destination = directory.path().join("serial-tail.wav");
        export_wav(&project, directory.path(), &destination, 1_000).unwrap();
        let wave = load_wave(destination).unwrap();
        assert!(wave.samples.len() > 4_000);
        assert!(
            wave.samples[3_990..4_020]
                .iter()
                .any(|frame| frame[0] > 0.4)
        );
        project.tracks[0].effects[0].settings = EffectSettings::Delay {
            time_ms: 2_000.0,
            feedback: 0.95,
            mix: 1.0,
            repeats_low_pass_hz: None,
        };
        let renderer = Renderer::new(project, directory.path(), 1_000).unwrap();
        assert_eq!(effect_render_tail_frames(&renderer), 30_000);
    }

    #[test]
    fn freeze_retains_pre_effect_audio_and_playback_applies_effects_exactly_once() {
        let directory = tempfile::tempdir().unwrap();
        let mut project = effect_wave_fixture(directory.path(), 1_000, &[[0.25, -0.125]; 64]);
        project.tracks[0]
            .effects
            .push(effect(EffectSettings::Gain { gain_db: 6.0 }));
        project
            .master_effects
            .push(effect(EffectSettings::Gain { gain_db: -6.0 }));
        let cache = directory.path().join("pre-fx-cache.wav");
        render_track_cache(&project, directory.path(), &cache, 1_000).unwrap();
        let wave = load_wave(&cache).unwrap();
        assert_eq!(wave.samples[0], [0.25, -0.125]);
        let mut expected_renderer =
            Renderer::new(project.clone(), directory.path(), 1_000).unwrap();
        expected_renderer.play();
        let mut expected = [[0.0; 2]; 32];
        expected_renderer.render(&[], &mut expected).unwrap();
        let signature = project.render_signature(&project.tracks[0]);
        project.tracks[0].render_cache = Some(crate::model::TrackRenderCache {
            path: cache.to_string_lossy().into_owned(),
            signature: signature.clone(),
            length_beats: project.beat_at_seconds(wave.duration_seconds()),
            storage: crate::cache::CacheStorage::Persistent,
        });
        let mut frozen = Renderer::new(project.clone(), directory.path(), 1_000).unwrap();
        assert!(frozen.tracks[0].frozen);
        frozen.play();
        let mut actual = [[0.0; 2]; 32];
        frozen.render(&[], &mut actual).unwrap();
        assert_eq!(actual, expected);
        project.tracks[0].effects[0].settings = EffectSettings::Gain { gain_db: 12.0 };
        assert_eq!(project.render_signature(&project.tracks[0]), signature);
        frozen.set_project(project, directory.path()).unwrap();
        assert!(frozen.tracks[0].frozen);
        frozen.seek(0.0);
        frozen.render(&[], &mut actual).unwrap();
        assert!(actual[0][0] > expected[0][0] * 1.9);
    }

    #[test]
    fn switching_from_asio_44100_negotiates_both_usb_endpoints_at_48000() {
        let range = |min, max| {
            cpal::SupportedStreamConfigRange::new(
                2,
                cpal::SampleRate(min),
                cpal::SampleRate(max),
                cpal::SupportedBufferSize::Unknown,
                cpal::SampleFormat::F32,
            )
        };
        let output = [range(44100, 96000)];
        let input = [range(48000, 48000)];
        let rates = common_sample_rates(&output, Some(&input));
        assert_eq!(rates, vec![48000]);
        assert_eq!(negotiated_sample_rate(44100, &rates).unwrap(), 48000);
        assert_eq!(negotiated_sample_rate(48000, &rates).unwrap(), 48000);
        let mismatched_output = [range(44100, 44100)];
        assert!(
            negotiated_sample_rate(
                44100,
                &common_sample_rates(&mismatched_output, Some(&input))
            )
            .is_err()
        );
    }

    #[test]
    fn tempo_steps_and_ramps_drive_render_clock_without_stretching_audio() {
        use crate::tempo::{TempoCurve, TempoPoint};
        for points in [
            vec![TempoPoint::new(4.0, 60.0, TempoCurve::Step)],
            vec![
                TempoPoint::new(0.0, 80.0, TempoCurve::Linear),
                TempoPoint::new(16.0, 120.0, TempoCurve::Step),
            ],
        ] {
            let mut project = Project::new();
            project.set_tempo_map(points).unwrap();
            project.add_track(TrackKind::Audio);
            let expected = project.advance_beats(0.0, 4.0);
            let mut renderer = Renderer::new(project, Path::new("."), 1_000).unwrap();
            renderer.tracks[0].audio.push(AudioAsset {
                start: 0.0,
                end: expected,
                offset_seconds: 0.5,
                edit: Default::default(),
                wave: Arc::new(WaveData {
                    samples: (0..5_000).map(|i| [i as f32 / 10_000.0; 2]).collect(),
                    sample_rate: 1_000,
                }),
            });
            renderer.play();
            let mut output = vec![[0.0; 2]; 4_000];
            renderer.render(&[], &mut output).unwrap();
            assert!((renderer.position - expected).abs() < 1e-9);
            for (index, frame) in output.iter().enumerate() {
                let source = (index + 500) as f32 / 10_000.0;
                assert!(
                    (frame[0] - source).abs() < 1e-6,
                    "sample {index}: {frame:?}"
                );
                assert_eq!(frame[0], frame[1]);
            }
        }
    }

    #[test]
    fn tempo_map_controls_export_duration_count_in_and_audible_cursor() {
        use crate::tempo::{TempoCurve, TempoPoint};
        let mut project = Project::new();
        project
            .set_tempo_map(vec![TempoPoint::new(4.0, 60.0, TempoCurve::Step)])
            .unwrap();
        let id = project.add_track(TrackKind::Midi);
        project
            .find_track_mut(id)
            .unwrap()
            .clips
            .push(crate::model::Clip::midi("Clock", 0.0, 8.0, Vec::new()));
        let directory = tempfile::tempdir().unwrap();
        let destination = directory.path().join("tempo.wav");
        export_wav(&project, directory.path(), &destination, 1_000).unwrap();
        // 4 beats at120 +4 beats at60 +the existing2s release allowance.
        assert_eq!(load_wave(&destination).unwrap().samples.len(), 8_000);
        let timing = project.tempo_timeline();
        assert!((audible_position(4.1, 200, Duration::ZERO, &timing, 1_000) - 3.8).abs() < 1e-9);
        let mut renderer = Renderer::new(project, directory.path(), 1_000).unwrap();
        renderer.seek(4.0);
        renderer.start_count_in(Uuid::new_v4(), 4.0).unwrap();
        assert_eq!(renderer.count_in.as_ref().unwrap().total_frames, 4_000);
    }

    #[test]
    fn delayed_cursor_wraps_only_after_loop_playback_has_wrapped() {
        use crate::tempo::{TempoCurve, TempoPoint};
        let tempo =
            TempoTimeline::new(120.0, &[TempoPoint::new(6.0, 60.0, TempoCurve::Step)]).unwrap();
        assert!(
            (audible_loop_position(4.1, 100, Duration::ZERO, &tempo, 1_000, None) - 3.9).abs()
                < 1e-9
        );
        assert!(
            (audible_loop_position(4.1, 100, Duration::ZERO, &tempo, 1_000, Some([4.0, 8.0]))
                - 7.95)
                .abs()
                < 1e-9
        );
        // The buffer can span more than one very short loop.
        let result =
            audible_loop_position(4.1, 6_100, Duration::ZERO, &tempo, 1_000, Some([4.0, 8.0]));
        assert!((4.0..8.0).contains(&result));
    }

    #[test]
    fn legacy_audio_settings_default_to_unprocessed_input() {
        let settings: AudioSettings = serde_json::from_str(
            r#"{"input_device":null,"output_device":null,"sample_rate":48000,"buffer_size":256}"#,
        )
        .unwrap();
        assert_eq!(
            settings.input_processing,
            InputProcessingSettings::default()
        );
        assert_eq!(settings.backend, AudioBackend::System);
        assert!(settings.raw_input && settings.low_latency);
        assert_eq!(settings.input_pair, [0, 1]);
        assert_eq!(settings.output_pair, [0, 1]);
        assert_eq!(settings.playback_buffer_periods, 0);
        assert!(!settings.auto_low_latency_recording);
        let mut customized = settings;
        customized.playback_buffer_periods = 3;
        customized.auto_low_latency_recording = true;
        let roundtrip: AudioSettings =
            serde_json::from_str(&serde_json::to_string(&customized).unwrap()).unwrap();
        assert_eq!(roundtrip.playback_buffer_periods, 3);
        assert!(roundtrip.auto_low_latency_recording);
    }

    #[test]
    fn simultaneous_mono_and_stereo_writers_preserve_distinct_inputs_and_shared_boundary() {
        let directory = tempfile::tempdir().unwrap();
        let shared = Shared::default();
        shared.direct_monitor.store(true, Ordering::Relaxed);
        shared.input_channels.store(2, Ordering::Relaxed);
        let (events, receiver) = unbounded();
        let targets: Vec<_> = [
            AudioInputSource::Mono1,
            AudioInputSource::Mono2,
            AudioInputSource::Stereo,
        ]
        .into_iter()
        .enumerate()
        .map(|(index, input_source)| AudioRecordTarget {
            track_id: Uuid::new_v4(),
            path: directory.path().join(format!("source-{index}.wav")),
            input_source,
        })
        .collect();
        let originals = targets.clone();
        let request = Uuid::new_v4();
        let mut recording = Some(
            start_recording_writers(
                targets,
                8.5,
                48_000,
                CaptureStart::CountIn(request),
                &shared,
                &events,
            )
            .unwrap(),
        );
        let (mut producer, mut input) = RingBuffer::new(1_024);
        let mut capture = InputCapture::new(48_000);
        let boundary = std::time::Instant::now();
        for _ in 0..128 {
            producer
                .push(CapturedFrame {
                    samples: [0.9, -0.9],
                    at: boundary - Duration::from_millis(1),
                    source_key: 0,
                })
                .unwrap();
        }
        capture.drain(&mut input, &mut recording, &shared, &events, 48_000);
        assert!(
            shared
                .recording_previews
                .lock()
                .unwrap()
                .iter()
                .all(|preview| preview.frames == 0)
        );
        recording.as_mut().unwrap().capture_start = CaptureStart::At(boundary);
        let samples: Vec<_> = (0..1_024)
            .map(|index| {
                let t = index as f32 / 48_000.0;
                [
                    0.7 * (t * std::f32::consts::TAU * 211.0).sin(),
                    0.05 * (t * std::f32::consts::TAU * 997.0).sin(),
                ]
            })
            .collect();
        for (index, sample) in samples.iter().enumerate() {
            producer
                .push(CapturedFrame {
                    samples: *sample,
                    at: boundary + Duration::from_secs_f64(index as f64 / 48_000.0),
                    source_key: 0,
                })
                .unwrap();
        }
        capture.drain(&mut input, &mut recording, &shared, &events, 48_000);
        // Updating the UI/worker preset does not reroute a latched take.
        capture.processor.set_settings(InputProcessingSettings {
            channel: InputChannel::Mono1,
            gain_db: 36.0,
            mode: InputMode::NoiseIsolated,
            ..Default::default()
        });
        let previews = shared.recording_previews.lock().unwrap().clone();
        assert_eq!(previews.len(), 3);
        assert!(
            previews
                .iter()
                .all(|preview| preview.frames == 1_024 && preview.start_beat == 8.5)
        );
        finish_recording(&mut recording, &shared);
        let mut completed = HashSet::new();
        for _ in 0..3 {
            match receiver.recv_timeout(Duration::from_secs(3)).unwrap() {
                EngineEvent::RecordingComplete {
                    track_id,
                    start_beat,
                    frames,
                    ..
                } => {
                    assert_eq!(frames, 1_024);
                    assert_eq!(start_beat, 8.5);
                    completed.insert(track_id);
                }
                _ => panic!("Unexpected recording event"),
            }
        }
        for target in originals {
            assert!(completed.contains(&target.track_id));
            let mut reader = hound::WavReader::open(target.path).unwrap();
            assert_eq!(reader.spec().channels, target.input_source.channels());
            let actual: Vec<_> = reader.samples::<f32>().map(Result::unwrap).collect();
            let expected: Vec<_> = samples
                .iter()
                .flat_map(|sample| match target.input_source {
                    AudioInputSource::Mono1 => vec![sample[0]],
                    AudioInputSource::Mono2 => vec![sample[1]],
                    AudioInputSource::Stereo => sample.to_vec(),
                })
                .collect();
            assert_eq!(actual, expected);
        }
        assert!(shared.recording_previews.lock().unwrap().is_empty());
    }

    #[test]
    fn batch_preparation_failure_rolls_back_new_wavs_without_touching_existing_file() {
        let directory = tempfile::tempdir().unwrap();
        let created = directory.path().join("new.wav");
        let protected = directory.path().join("existing.wav");
        std::fs::write(&protected, b"keep original").unwrap();
        let shared = Shared::default();
        let (events, receiver) = unbounded();
        let targets = vec![
            AudioRecordTarget {
                track_id: Uuid::new_v4(),
                path: created.clone(),
                input_source: AudioInputSource::Mono1,
            },
            AudioRecordTarget {
                track_id: Uuid::new_v4(),
                path: protected.clone(),
                input_source: AudioInputSource::Mono2,
            },
        ];
        assert!(
            start_recording_writers(
                targets,
                0.0,
                48_000,
                CaptureStart::Immediate,
                &shared,
                &events
            )
            .is_err()
        );
        assert!(!created.exists());
        assert_eq!(std::fs::read(protected).unwrap(), b"keep original");
        assert!(shared.recording_sender.lock().unwrap().is_none());
        assert!(shared.recording_previews.lock().unwrap().is_empty());
        assert!(receiver.try_recv().is_err());
    }

    #[test]
    fn cancelled_batch_count_in_finalizes_all_sources_without_preroll_audio() {
        let directory = tempfile::tempdir().unwrap();
        let shared = Shared::default();
        let (events, receiver) = unbounded();
        let targets: Vec<_> = [AudioInputSource::Mono1, AudioInputSource::Mono2]
            .into_iter()
            .enumerate()
            .map(|(index, input_source)| AudioRecordTarget {
                track_id: Uuid::new_v4(),
                path: directory.path().join(format!("cancel-{index}.wav")),
                input_source,
            })
            .collect();
        let paths: Vec<_> = targets.iter().map(|target| target.path.clone()).collect();
        let mut recording = Some(
            start_recording_writers(
                targets,
                4.0,
                48_000,
                CaptureStart::CountIn(Uuid::new_v4()),
                &shared,
                &events,
            )
            .unwrap(),
        );
        let (mut producer, mut input) = RingBuffer::new(128);
        for _ in 0..128 {
            producer
                .push(CapturedFrame {
                    samples: [0.7, -0.4],
                    at: std::time::Instant::now(),
                    source_key: 0,
                })
                .unwrap();
        }
        InputCapture::new(48_000).drain(&mut input, &mut recording, &shared, &events, 48_000);
        finish_recording(&mut recording, &shared);
        for _ in 0..2 {
            assert!(matches!(
                receiver.recv_timeout(Duration::from_secs(3)).unwrap(),
                EngineEvent::RecordingComplete { frames: 0, .. }
            ));
        }
        for path in paths {
            assert_eq!(hound::WavReader::open(path).unwrap().duration(), 0);
        }
    }

    #[test]
    fn batch_stop_applies_one_timestamp_cutoff_to_every_source() {
        let directory = tempfile::tempdir().unwrap();
        let shared = Shared::default();
        shared.direct_monitor.store(true, Ordering::Relaxed);
        let (events, receiver) = unbounded();
        let targets: Vec<_> = [AudioInputSource::Mono1, AudioInputSource::Mono2]
            .into_iter()
            .enumerate()
            .map(|(index, input_source)| AudioRecordTarget {
                track_id: Uuid::new_v4(),
                path: directory.path().join(format!("cutoff-{index}.wav")),
                input_source,
            })
            .collect();
        let paths: Vec<_> = targets.iter().map(|target| target.path.clone()).collect();
        let cutoff = std::time::Instant::now();
        let mut recording = Some(
            start_recording_writers(
                targets,
                3.0,
                1_000,
                CaptureStart::At(cutoff - Duration::from_millis(100)),
                &shared,
                &events,
            )
            .unwrap(),
        );
        let (mut producer, mut input) = RingBuffer::new(256);
        for index in 0..256 {
            producer
                .push(CapturedFrame {
                    samples: [index as f32 / 256.0, -(index as f32) / 512.0],
                    at: cutoff - Duration::from_millis(128) + Duration::from_millis(index),
                    source_key: 0,
                })
                .unwrap();
        }
        request_recording_stop(&shared, cutoff);
        finalize_captured_recording(
            cutoff,
            &mut InputCapture::new(1_000),
            &mut input,
            &mut recording,
            &shared,
            &events,
            1_000,
        );
        for _ in 0..2 {
            assert!(matches!(
                receiver.recv_timeout(Duration::from_secs(3)).unwrap(),
                EngineEvent::RecordingComplete { frames: 101, .. }
            ));
        }
        for (index, path) in paths.into_iter().enumerate() {
            let samples: Vec<_> = hound::WavReader::open(path)
                .unwrap()
                .samples::<f32>()
                .map(Result::unwrap)
                .collect();
            assert_eq!(samples.len(), 101);
            assert_eq!(
                samples[0],
                if index == 0 {
                    28.0 / 256.0
                } else {
                    -28.0 / 512.0
                }
            );
            assert_eq!(
                samples[100],
                if index == 0 {
                    128.0 / 256.0
                } else {
                    -128.0 / 512.0
                }
            );
        }
    }

    #[test]
    fn input_backlog_is_trimmed_only_for_monitoring_and_complete_take_remains_intact() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("backlog.wav");
        let shared = Shared::default();
        shared.input_buffer_frames.store(480, Ordering::Relaxed);
        shared.output_buffer_frames.store(480, Ordering::Relaxed);
        let (events, receiver) = unbounded();
        let track = Uuid::new_v4();
        let mut recording = Some(
            start_recording_writer(
                track,
                path.clone(),
                7.25,
                48_000,
                CaptureStart::Immediate,
                &shared,
                &events,
            )
            .unwrap(),
        );
        let (mut producer, mut consumer) = RingBuffer::new(4096);
        for index in 0..4096 {
            producer
                .push(CapturedFrame {
                    source_key: 0,
                    samples: [index as f32 / 4096.0, -0.25],
                    at: std::time::Instant::now(),
                })
                .unwrap();
        }
        let mut capture = InputCapture::new(48_000);
        capture.drain(&mut consumer, &mut recording, &shared, &events, 48_000);
        assert_eq!(capture.monitor.len(), 1088);
        assert_eq!(capture.monitor.rebuffers, 1);
        let mut monitored = [[0.0; 2]; BLOCK];
        capture.monitor.render(&mut monitored, 48_000);
        assert!(monitored[127][0] > 0.76);
        let preview = shared
            .recording_preview
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .clone();
        assert_eq!(
            (preview.track_id, preview.start_beat, preview.frames),
            (track, 7.25, 4096)
        );
        assert!(preview.peaks.iter().any(|peak| peak.max > 0.99));
        finish_recording(&mut recording, &shared);
        assert!(matches!(
            receiver.recv_timeout(Duration::from_secs(3)).unwrap(),
            EngineEvent::RecordingComplete { frames: 4096, .. }
        ));
        let samples = hound::WavReader::open(path)
            .unwrap()
            .samples::<f32>()
            .map(Result::unwrap)
            .collect::<Vec<_>>();
        assert_eq!(samples.len(), 8192);
        assert_eq!(samples[0], 0.0);
        assert_eq!(samples[8190], 4095.0 / 4096.0);
        assert_eq!(output_queue_target(480, 48_000, 1), 480);
    }

    #[test]
    fn recording_second_interface_input_keeps_guitar_signal_and_centers_it() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("input-two.wav");
        let shared = Shared::default();
        shared.input_channels.store(2, Ordering::Relaxed);
        shared.input_buffer_frames.store(480, Ordering::Relaxed);
        let (events, receiver) = unbounded();
        let mut recording = Some(
            start_recording_writer(
                Uuid::new_v4(),
                path.clone(),
                0.0,
                48_000,
                CaptureStart::Immediate,
                &shared,
                &events,
            )
            .unwrap(),
        );
        let (mut producer, mut consumer) = RingBuffer::new(1024);
        let at = std::time::Instant::now();
        for index in 0..1024 {
            producer
                .push(CapturedFrame {
                    source_key: 0,
                    samples: [0.0, index as f32 / 2048.0],
                    at,
                })
                .unwrap();
        }
        let mut capture = InputCapture::new(48_000);
        capture.processor.set_settings(InputProcessingSettings {
            channel: InputChannel::Mono2,
            ..Default::default()
        });
        capture.drain(&mut consumer, &mut recording, &shared, &events, 48_000);
        assert_eq!(
            f32::from_bits(shared.input_peak.load(Ordering::Relaxed)),
            1023.0 / 2048.0
        );
        finish_recording(&mut recording, &shared);
        assert!(matches!(
            receiver.recv_timeout(Duration::from_secs(3)).unwrap(),
            EngineEvent::RecordingComplete { frames: 1024, .. }
        ));
        let samples = hound::WavReader::open(path)
            .unwrap()
            .samples::<f32>()
            .map(Result::unwrap)
            .collect::<Vec<_>>();
        for (index, frame) in samples.as_chunks::<2>().0.iter().enumerate() {
            assert_eq!(frame, &[index as f32 / 2048.0; 2]);
        }
    }

    #[test]
    fn stalled_recording_backlog_keeps_capture_source_and_raw_gain_after_settings_change() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("capture-routes.wav");
        let shared = Shared::default();
        shared.direct_monitor.store(true, Ordering::Relaxed);
        shared.input_channels.store(2, Ordering::Relaxed);
        let (events, receiver) = unbounded();
        let mut recording = Some(
            start_recording_writer(
                Uuid::new_v4(),
                path.clone(),
                0.0,
                48_000,
                CaptureStart::Immediate,
                &shared,
                &events,
            )
            .unwrap(),
        );
        let (mut producer, mut input) = RingBuffer::new(BLOCK * 2);
        let mut callback_processor = InputProcessor::new(48_000);
        let at = std::time::Instant::now();
        let mut expected = Vec::new();
        for channel in [InputChannel::Mono1, InputChannel::Mono2] {
            let settings = InputProcessingSettings {
                channel,
                ..Default::default()
            };
            callback_processor.set_settings(settings);
            for index in 0..BLOCK {
                let mut captured = [0.25, if index % 2 == 0 { 1e-7 } else { -2e-8 }];
                callback_processor.process(std::slice::from_mut(&mut captured));
                expected.push(captured);
                producer
                    .push(CapturedFrame {
                        samples: captured,
                        at,
                        source_key: input_source_key(settings),
                    })
                    .unwrap();
            }
        }
        // The worker resumes after the UI has selected a different source,
        // processing preset and gain. Already captured mic/guitar frames must
        // match what monitoring heard, rather than this later configuration.
        let mut capture = InputCapture::new(48_000);
        capture.processor.set_settings(InputProcessingSettings {
            channel: InputChannel::Mono1,
            mode: InputMode::NoiseIsolated,
            gain_db: 36.0,
            noise_floor_db: -30.0,
        });
        capture.drain(&mut input, &mut recording, &shared, &events, 48_000);
        finish_recording(&mut recording, &shared);
        assert!(
            matches!(receiver.recv_timeout(Duration::from_secs(1)).unwrap(),
            EngineEvent::RecordingComplete { frames, .. } if frames == (BLOCK * 2) as u64)
        );
        assert_eq!(load_wave(path).unwrap().samples, expected);
        assert_eq!(expected[0], [0.25; 2]);
        assert_eq!(expected[BLOCK], [1e-7; 2]);
    }

    #[test]
    fn stop_recording_drains_captured_backlog_through_cutoff_and_excludes_later_frames() {
        for count_in in [false, true] {
            let directory = tempfile::tempdir().unwrap();
            let path = directory.path().join("stop-backlog.wav");
            let shared = Shared::default();
            let (events, receiver) = unbounded();
            let cutoff = std::time::Instant::now();
            let start = cutoff - Duration::from_millis(300);
            let capture_start = if count_in {
                CaptureStart::At(start)
            } else {
                CaptureStart::Immediate
            };
            let mut recording = Some(
                start_recording_writer(
                    Uuid::new_v4(),
                    path.clone(),
                    7.25,
                    1_000,
                    capture_start,
                    &shared,
                    &events,
                )
                .unwrap(),
            );
            let (mut producer, mut input) = RingBuffer::new(512);
            for index in 0..512 {
                producer
                    .push(CapturedFrame {
                        source_key: 0,
                        samples: [index as f32 / 512.0, -0.25],
                        at: cutoff - Duration::from_millis(400) + Duration::from_millis(index),
                    })
                    .unwrap();
            }
            // The UI publishes its cutoff immediately, while input is still
            // waiting for a worker delayed by an output/DSP call.
            assert!(request_recording_stop(&shared, cutoff).is_some());
            assert!(request_recording_stop(&shared, cutoff + Duration::from_secs(1)).is_none());
            let mut capture = InputCapture::new(1_000);
            finalize_captured_recording(
                cutoff,
                &mut capture,
                &mut input,
                &mut recording,
                &shared,
                &events,
                1_000,
            );
            let first = if count_in { 100 } else { 0 };
            let count = 401 - first;
            assert!(
                matches!(receiver.recv_timeout(Duration::from_secs(3)).unwrap(), EngineEvent::RecordingComplete { frames, .. } if frames == count)
            );
            let wave = load_wave(path).unwrap();
            assert_eq!(wave.samples.len(), count as usize);
            assert_eq!(wave.samples[0], [first as f32 / 512.0, -0.25]);
            assert_eq!(wave.samples.last().unwrap(), &[400.0 / 512.0, -0.25]);
            assert!(recording.is_none());
        }
    }

    #[test]
    fn recording_stop_waits_for_late_capture_callback_and_preserves_each_dry_source() {
        for count_in in [false, true] {
            let directory = tempfile::tempdir().unwrap();
            let shared = Shared::default();
            shared.direct_monitor.store(true, Ordering::Relaxed);
            let (events, receiver) = unbounded();
            let cutoff = std::time::Instant::now();
            let targets: Vec<_> = [AudioInputSource::Mono1, AudioInputSource::Mono2]
                .into_iter()
                .enumerate()
                .map(|(index, input_source)| AudioRecordTarget {
                    track_id: Uuid::new_v4(),
                    path: directory.path().join(format!("late-{index}.wav")),
                    input_source,
                })
                .collect();
            let paths: Vec<_> = targets.iter().map(|target| target.path.clone()).collect();
            let mut recording = Some(
                start_recording_writers(
                    targets,
                    8.0,
                    1_000,
                    if count_in {
                        CaptureStart::At(cutoff - Duration::from_millis(4))
                    } else {
                        CaptureStart::Immediate
                    },
                    &shared,
                    &events,
                )
                .unwrap(),
            );
            let (mut producer, mut input) = RingBuffer::new(16);
            for index in 0..3 {
                producer
                    .push(CapturedFrame {
                        source_key: 0,
                        samples: [index as f32 + 0.25, -(index as f32) - 0.5],
                        at: cutoff - Duration::from_millis(5 - index),
                    })
                    .unwrap();
            }
            let mut capture = InputCapture::new(1_000);
            finalize_captured_recording(
                cutoff,
                &mut capture,
                &mut input,
                &mut recording,
                &shared,
                &events,
                1_000,
            );
            assert!(
                recording.is_some(),
                "An undelivered callback can still precede Stop"
            );
            assert!(receiver.try_recv().is_err());
            for index in 3..8 {
                producer
                    .push(CapturedFrame {
                        source_key: 0,
                        samples: [index as f32 + 0.25, -(index as f32) - 0.5],
                        at: cutoff - Duration::from_millis(5) + Duration::from_millis(index),
                    })
                    .unwrap();
            }
            capture.drain(&mut input, &mut recording, &shared, &events, 1_000);
            finish_stopped_recording(&capture, &mut recording, &shared, &events, cutoff);
            assert!(recording.is_none());
            let first = usize::from(count_in);
            for _ in 0..2 {
                assert!(matches!(
                    receiver.recv_timeout(Duration::from_secs(3)).unwrap(),
                    EngineEvent::RecordingComplete { frames, start_beat: 8.0, .. }
                    if frames == (6 - first) as u64
                ));
            }
            for (source, path) in paths.into_iter().enumerate() {
                let samples: Vec<f32> = hound::WavReader::open(path)
                    .unwrap()
                    .samples::<f32>()
                    .map(Result::unwrap)
                    .collect();
                let expected: Vec<f32> = (first..6)
                    .map(|index| {
                        if source == 0 {
                            index as f32 + 0.25
                        } else {
                            -(index as f32) - 0.5
                        }
                    })
                    .collect();
                assert_eq!(samples, expected);
            }
        }
    }

    #[test]
    fn recording_stop_has_a_bound_when_the_input_clock_disappears() {
        let directory = tempfile::tempdir().unwrap();
        let shared = Shared::default();
        let (events, receiver) = unbounded();
        let cutoff = std::time::Instant::now();
        let path = directory.path().join("disconnected.wav");
        let mut recording = Some(
            start_recording_writer(
                Uuid::new_v4(),
                path.clone(),
                0.0,
                48_000,
                CaptureStart::Immediate,
                &shared,
                &events,
            )
            .unwrap(),
        );
        let (_producer, mut input) = RingBuffer::new(16);
        let mut capture = InputCapture::new(48_000);
        finalize_captured_recording(
            cutoff,
            &mut capture,
            &mut input,
            &mut recording,
            &shared,
            &events,
            48_000,
        );
        assert!(recording.is_some());
        finish_stopped_recording(
            &capture,
            &mut recording,
            &shared,
            &events,
            cutoff + Duration::from_secs(2),
        );
        assert!(recording.is_none());
        assert!(matches!(
            receiver.recv_timeout(Duration::from_secs(3)).unwrap(),
            EngineEvent::RecordingComplete { frames: 0, .. }
        ));
        assert!(
            matches!(receiver.recv_timeout(Duration::from_secs(3)).unwrap(),
            EngineEvent::Message(message) if message.contains("stop boundary"))
        );
        assert_eq!(hound::WavReader::open(path).unwrap().duration(), 0);
    }

    #[test]
    fn stop_pause_and_shutdown_wait_for_delayed_capture_before_completing_barriers() {
        for transport in 0..3 {
            let directory = tempfile::tempdir().unwrap();
            let path = directory.path().join("delayed-worker.wav");
            let shared = Arc::new(Shared::default());
            shared.direct_monitor.store(true, Ordering::Relaxed);
            shared.running.store(true, Ordering::Relaxed);
            let (tx, rx) = unbounded();
            let (events, receiver) = unbounded();
            let (mut producer, _output) = RingBuffer::new(BLOCK * 4);
            let (mut input_producer, input) = RingBuffer::new(16);
            let worker_shared = shared.clone();
            let worker = thread::spawn(move || {
                render_worker(rx, events, worker_shared, &mut producer, input, 1_000);
            });
            let track = Uuid::new_v4();
            tx.send(Command::Record(track, path.clone(), 2.0)).unwrap();
            let deadline = std::time::Instant::now() + Duration::from_secs(5);
            while !shared.recording.load(Ordering::Relaxed) {
                assert!(std::time::Instant::now() < deadline);
                thread::sleep(Duration::from_millis(1));
            }
            let cutoff = std::time::Instant::now();
            for index in 0..3 {
                input_producer
                    .push(CapturedFrame {
                        source_key: 0,
                        samples: [index as f32 + 0.25, -0.5],
                        at: cutoff - Duration::from_millis(5 - index),
                    })
                    .unwrap();
            }
            tx.send(Command::StopRecord(cutoff)).unwrap();
            tx.send(match transport {
                0 => Command::Stop,
                1 => Command::Pause(2.0),
                _ => Command::Shutdown,
            })
            .unwrap();
            let (done, wait) = bounded(1);
            tx.send(Command::Barrier(done)).unwrap();
            assert!(matches!(
                wait.recv_timeout(Duration::from_millis(40)),
                Err(crossbeam_channel::RecvTimeoutError::Timeout)
            ));
            assert!(
                receiver.try_recv().is_err(),
                "The WAV must await delayed capture"
            );
            for index in 3..8 {
                input_producer
                    .push(CapturedFrame {
                        source_key: 0,
                        samples: [index as f32 + 0.25, -0.5],
                        at: cutoff - Duration::from_millis(5) + Duration::from_millis(index),
                    })
                    .unwrap();
            }
            wait.recv_timeout(Duration::from_secs(3)).unwrap();
            assert!(
                matches!(receiver.recv_timeout(Duration::from_secs(3)).unwrap(),
                EngineEvent::RecordingComplete { track_id, frames: 6, start_beat: 2.0, .. }
                if track_id == track)
            );
            assert_eq!(
                load_wave(path).unwrap().samples,
                (0..6)
                    .map(|index| [index as f32 + 0.25, -0.5])
                    .collect::<Vec<_>>()
            );
            if transport != 2 {
                tx.send(Command::Shutdown).unwrap();
            }
            assert!(finish_worker(worker, Duration::from_secs(3)));
        }
    }

    #[test]
    fn independent_stop_fallback_reports_an_unconfirmed_capture_boundary() {
        let directory = tempfile::tempdir().unwrap();
        let shared = Shared::default();
        let (events, receiver) = unbounded();
        let cutoff = std::time::Instant::now();
        let mut recording = Some(
            start_recording_writer(
                Uuid::new_v4(),
                directory.path().join("fallback-warning.wav"),
                0.0,
                48_000,
                CaptureStart::Immediate,
                &shared,
                &events,
            )
            .unwrap(),
        );
        let (_producer, mut input) = RingBuffer::new(16);
        let mut capture = InputCapture::new(48_000);
        finalize_captured_recording(
            cutoff,
            &mut capture,
            &mut input,
            &mut recording,
            &shared,
            &events,
            48_000,
        );
        let sink_id = shared.recording_sender.lock().unwrap().as_ref().unwrap().id;
        disconnect_stopped_recording(&shared, sink_id);
        finish_stopped_recording(&capture, &mut recording, &shared, &events, cutoff);
        assert!(recording.is_none());
        assert!(matches!(
            receiver.recv_timeout(Duration::from_secs(3)).unwrap(),
            EngineEvent::RecordingComplete { frames: 0, .. }
        ));
        assert!(
            matches!(receiver.recv_timeout(Duration::from_secs(3)).unwrap(),
            EngineEvent::Message(message) if message.contains("stop boundary"))
        );
    }

    #[test]
    fn worker_cleanup_preserves_queued_capture_after_input_is_paused() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("paused-input-tail.wav");
        let shared = Arc::new(Shared::default());
        shared.direct_monitor.store(true, Ordering::Relaxed);
        shared.running.store(true, Ordering::Relaxed);
        let (tx, rx) = unbounded();
        let (events, receiver) = unbounded();
        let (mut producer, _output) = RingBuffer::new(BLOCK * 4);
        let (mut input_producer, input) = RingBuffer::new(16);
        let worker_shared = shared.clone();
        let worker = thread::spawn(move || {
            render_worker(rx, events, worker_shared, &mut producer, input, 1_000);
        });
        let track = Uuid::new_v4();
        tx.send(Command::Record(track, path.clone(), 1.0)).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !shared.recording.load(Ordering::Relaxed) {
            assert!(std::time::Instant::now() < deadline);
            thread::sleep(Duration::from_millis(1));
        }
        // Model destruction after stream pause: publish its cutoff, leave
        // the writer connected, and stop with delivered capture still queued.
        let cutoff = std::time::Instant::now();
        assert!(request_recording_stop(&shared, cutoff).is_some());
        for index in 0..8 {
            input_producer
                .push(CapturedFrame {
                    source_key: 0,
                    samples: [index as f32 + 0.25, -0.5],
                    at: cutoff - Duration::from_millis(5) + Duration::from_millis(index),
                })
                .unwrap();
        }
        shared.running.store(false, Ordering::Relaxed);
        if let Some(render_thread) = shared.render_thread.get() {
            render_thread.unpark();
        }
        assert!(finish_worker(worker, Duration::from_secs(3)));
        assert!(
            matches!(receiver.recv_timeout(Duration::from_secs(3)).unwrap(),
            EngineEvent::RecordingComplete { track_id, frames: 6, start_beat: 1.0, .. }
            if track_id == track)
        );
        assert_eq!(
            load_wave(path).unwrap().samples,
            (0..6)
                .map(|index| [index as f32 + 0.25, -0.5])
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn stop_fallback_finalizes_independently_and_old_fallback_cannot_disconnect_a_new_take() {
        let directory = tempfile::tempdir().unwrap();
        let shared = Shared::default();
        let (events, receiver) = unbounded();
        let mut old_recording = Some(
            start_recording_writer(
                Uuid::new_v4(),
                directory.path().join("old.wav"),
                0.0,
                48_000,
                CaptureStart::Immediate,
                &shared,
                &events,
            )
            .unwrap(),
        );
        shared.recording.store(true, Ordering::Relaxed);
        let cutoff = std::time::Instant::now();
        let old_id = request_recording_stop(&shared, cutoff).unwrap();
        assert!(
            request_recording_stop(&shared, cutoff).is_none(),
            "Only one fallback is scheduled per take"
        );
        // This is the timer's only operation; it requires no render progress.
        disconnect_stopped_recording(&shared, old_id);
        assert!(matches!(
            receiver.recv_timeout(Duration::from_secs(3)).unwrap(),
            EngineEvent::RecordingComplete { frames: 0, .. }
        ));
        assert!(!shared.recording.load(Ordering::Relaxed));
        finish_recording(&mut old_recording, &shared);
        let mut new_recording = Some(
            start_recording_writer(
                Uuid::new_v4(),
                directory.path().join("new.wav"),
                1.0,
                48_000,
                CaptureStart::Immediate,
                &shared,
                &events,
            )
            .unwrap(),
        );
        shared.recording.store(true, Ordering::Relaxed);
        disconnect_stopped_recording(&shared, old_id);
        assert!(shared.recording.load(Ordering::Relaxed));
        let (mut producer, mut input) = RingBuffer::new(BLOCK);
        producer
            .push(CapturedFrame {
                source_key: 0,
                samples: [0.25, -0.5],
                at: std::time::Instant::now(),
            })
            .unwrap();
        let mut capture = InputCapture::new(48_000);
        capture.drain(&mut input, &mut new_recording, &shared, &events, 48_000);
        finish_recording(&mut new_recording, &shared);
        assert!(matches!(
            receiver.recv_timeout(Duration::from_secs(3)).unwrap(),
            EngineEvent::RecordingComplete { frames: 1, .. }
        ));
        assert_eq!(
            load_wave(directory.path().join("new.wav")).unwrap().samples,
            [[0.25, -0.5]]
        );
    }

    #[test]
    fn pause_preserves_position_and_resume_advances_from_that_position() {
        let mut renderer = Renderer::new(Project::new(), Path::new("."), 48_000).unwrap();
        renderer.seek(7.25);
        renderer.play();
        renderer.render(&[], &mut [[0.0; 2]; BLOCK]).unwrap();
        renderer.pause();
        let position = renderer.position;
        renderer.render(&[], &mut [[0.0; 2]; BLOCK]).unwrap();
        assert_eq!(renderer.position, position);
        assert!(!renderer.playing);
        renderer.play();
        renderer.render(&[], &mut [[0.0; 2]; BLOCK]).unwrap();
        assert!(renderer.position > position);
    }
    // Native DLL/editor implementations may share process-global UI/factory
    // state. Each integration case gets the same one-at-a-time ownership as
    // the application's render worker, even with the default test scheduler.
    static INSTALLED_VST_TEST_LOCK: Mutex<()> = Mutex::new(());
    #[test]
    fn controller_queries_poll_without_waiting_and_report_disconnects() {
        let (sender, result) = bounded(1);
        let query = ControllerQuery {
            track_id: Uuid::new_v4(),
            instance_id: Uuid::new_v4(),
            reference: crate::model::PluginRef {
                path: "test.vst3".into(),
                class_id: "test".into(),
                name: "Test".into(),
                state: Vec::new(),
                parameters: Default::default(),
            },
            result,
            started: std::time::Instant::now(),
        };
        assert!(poll_controller_query::<u8>(&query).is_none());
        sender.send(Ok(42)).unwrap();
        assert_eq!(poll_controller_query(&query), Some(Ok(42)));
        drop(sender);
        assert!(
            poll_controller_query(&query)
                .unwrap()
                .unwrap_err()
                .contains("disconnected")
        );
    }

    #[test]
    fn controller_query_timeout_preserves_render_worker_progress() {
        let (_sender, result) = bounded::<Result<u8, String>>(1);
        let query = ControllerQuery {
            track_id: Uuid::new_v4(),
            instance_id: Uuid::new_v4(),
            reference: crate::model::PluginRef {
                path: "test.vst3".into(),
                class_id: "test".into(),
                name: "Test".into(),
                state: Vec::new(),
                parameters: Default::default(),
            },
            result,
            started: std::time::Instant::now() - Duration::from_secs(11),
        };
        assert!(
            poll_controller_query(&query)
                .unwrap()
                .unwrap_err()
                .contains("timed out")
        );
    }
    #[test]
    fn shutdown_worker_exits_even_when_output_ring_is_full() {
        let shared = Arc::new(Shared::default());
        shared.running.store(true, Ordering::Relaxed);
        let (tx, rx) = unbounded();
        let (event_tx, _event_rx) = unbounded();
        let (mut producer, _consumer) = RingBuffer::new(BLOCK);
        for _ in 0..BLOCK {
            producer.push([0.0; 2]).unwrap();
        }
        let (_input_producer, input) = RingBuffer::new(BLOCK);
        let worker_shared = shared.clone();
        let worker = thread::spawn(move || {
            render_worker(rx, event_tx, worker_shared, &mut producer, input, 48000)
        });
        tx.send(Command::Shutdown).unwrap();
        assert!(finish_worker(worker, Duration::from_secs(1)));
        assert!(!shared.running.load(Ordering::Relaxed));
    }
    #[test]
    fn controller_command_burst_replenishes_audio_before_the_final_acknowledgment() {
        let shared = Arc::new(Shared::default());
        shared.running.store(true, Ordering::Relaxed);
        shared
            .output_engine_period
            .store(BLOCK as u32, Ordering::Relaxed);
        shared.output_buffer_periods.store(4, Ordering::Relaxed);
        let (commands, receiver) = unbounded();
        let (events, _event_receiver) = unbounded();
        let (mut producer, mut consumer) = RingBuffer::new(BLOCK * 4);
        let (_capture, input) = RingBuffer::new(BLOCK);
        // Model a queued burst whose last control acknowledgment waits for
        // its caller. Playback must already be replenished before reaching
        // that later command; the caller never drains the acknowledgment
        // until it has observed the earlier backing frames.
        commands.send(Command::Play).unwrap();
        for _ in 0..512 {
            commands.send(Command::Metronome(true)).unwrap();
        }
        let (acknowledge, acknowledgment) = bounded(0);
        commands.send(Command::Barrier(acknowledge)).unwrap();
        let (done, completion) = bounded(1);
        commands.send(Command::Metronome(false)).unwrap();
        commands.send(Command::Barrier(done)).unwrap();
        let worker_shared = shared.clone();
        let worker = thread::spawn(move || {
            render_worker(
                receiver,
                events,
                worker_shared,
                &mut producer,
                input,
                48_000,
            );
        });
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while consumer.slots() == 0 && std::time::Instant::now() < deadline {
            thread::sleep(Duration::from_millis(1));
        }
        let queued_before_ack = consumer.slots();
        let frames: Vec<_> = std::iter::from_fn(|| consumer.pop().ok()).collect();
        let ack = acknowledgment.recv_timeout(Duration::from_secs(2));
        let complete = completion.recv_timeout(Duration::from_secs(2));
        commands.send(Command::Shutdown).unwrap();
        let stopped = finish_worker(worker, Duration::from_secs(2));
        assert!(stopped, "Control burst delayed engine shutdown");
        assert!(
            ack.is_ok() && complete.is_ok(),
            "FIFO acknowledgments were lost"
        );
        assert!(
            queued_before_ack >= BLOCK,
            "The render queue remained starved until the entire command burst completed"
        );
        assert!(
            has_native_audio(&frames),
            "The refilled frames must contain the backing cue"
        );
    }
    #[test]
    fn snapshot_barrier_completes_with_full_output_queue_without_advancing_count_in() {
        let shared = Arc::new(Shared::default());
        shared.running.store(true, Ordering::Relaxed);
        let (commands, receiver) = unbounded();
        let (events, event_receiver) = unbounded();
        let (mut producer, mut consumer) = RingBuffer::new(BLOCK);
        for _ in 0..BLOCK {
            producer.push([0.37, -0.19]).unwrap();
        }
        let (_capture, input) = RingBuffer::new(BLOCK);
        let worker_shared = shared.clone();
        let worker = thread::spawn(move || {
            render_worker(
                receiver,
                events,
                worker_shared,
                &mut producer,
                input,
                48_000,
            );
        });
        let (done, completion) = bounded(1);
        let request = Uuid::new_v4();
        commands.send(Command::Seek(7.25)).unwrap();
        commands.send(Command::CountIn(request, 4.0)).unwrap();
        commands.send(Command::GetState).unwrap();
        commands.send(Command::Barrier(done)).unwrap();
        let result = completion.recv_timeout(Duration::from_secs(1));
        commands.send(Command::Shutdown).unwrap();
        let stopped = finish_worker(worker, Duration::from_secs(1));
        assert!(
            result.is_ok(),
            "Snapshot waited for a stopped output consumer"
        );
        assert!(stopped);
        let events: Vec<_> = event_receiver.try_iter().collect();
        assert!(
            events
                .iter()
                .any(|event| matches!(event, EngineEvent::StateSnapshotComplete(Ok(()))))
        );
        assert!(
            !events
                .iter()
                .any(|event| matches!(event, EngineEvent::CountInComplete { .. }))
        );
        assert_eq!(
            f64::from_bits(shared.position.load(Ordering::Relaxed)),
            7.25
        );
        assert_eq!(
            f64::from_bits(shared.count_in_beats_remaining.load(Ordering::Relaxed)),
            4.0
        );
        assert_eq!(consumer.slots(), BLOCK);
        while let Ok(frame) = consumer.pop() {
            assert_eq!(frame, [0.37, -0.19], "Snapshot replaced queued audio");
        }
    }
    #[test]
    fn stuck_worker_join_is_bounded() {
        let worker = thread::spawn(|| thread::sleep(Duration::from_millis(150)));
        let start = std::time::Instant::now();
        assert!(!finish_worker(worker, Duration::from_millis(20)));
        assert!(start.elapsed() < Duration::from_millis(100));
    }
    #[test]
    fn cancelled_render_preserves_existing_destination() {
        let directory = tempfile::tempdir().unwrap();
        let destination = directory.path().join("song.wav");
        std::fs::write(&destination, b"existing export").unwrap();
        let cancelled = AtomicBool::new(true);
        let error = export_wav_with_cancel(
            &Project::new(),
            directory.path(),
            &destination,
            48000,
            &cancelled,
        )
        .unwrap_err();
        assert!(error.contains("cancelled"));
        assert_eq!(std::fs::read(&destination).unwrap(), b"existing export");
        assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 1);
    }

    #[test]
    fn offline_preparation_skips_native_missing_and_frozen_sources_without_moving_transport() {
        let (project, _) = native_synth_project(0.0, 0.5);
        let mut renderer = Renderer::new(project, Path::new("."), 48_000).unwrap();
        renderer.seek(1.0);
        assert_eq!(renderer.prepare_offline_sources(|| Ok(())).unwrap(), 0);
        assert_eq!(renderer.position, 1.0);
        assert!(!renderer.playing);
        renderer.tracks[0].track.plugin = Some(crate::model::PluginRef {
            path: "unavailable-bbc.vst3".into(),
            class_id: BBC_SYMPHONY_CLASS.into(),
            name: "Unloaded BBC".into(),
            state: Vec::new(),
            parameters: Default::default(),
        });
        // A retained instrument reference cannot instantiate another plug-in
        // during preparation; loading/frozen source selection happened earlier.
        assert!(renderer.tracks[0].plugin.is_none());
        assert_eq!(renderer.prepare_offline_sources(|| Ok(())).unwrap(), 0);
        renderer.tracks[0].frozen = true;
        assert_eq!(renderer.prepare_offline_sources(|| Ok(())).unwrap(), 0);
        let error = renderer
            .prepare_offline_sources(|| Err("preparation cancelled".into()))
            .unwrap_err();
        assert!(error.contains("cancelled"));
        assert_eq!(renderer.position, 1.0);
    }

    #[test]
    fn silent_bbc_source_rejects_offline_results_but_accepts_fader_silence_and_caches() {
        let (project, _) = native_synth_project(0.0, 0.5);
        let mut renderer = Renderer::new(project, Path::new("."), 48_000).unwrap();
        renderer.tracks[0].track.plugin = Some(crate::model::PluginRef {
            path: "unused-bbc-probe.vst3".into(),
            class_id: BBC_SYMPHONY_CLASS.to_ascii_lowercase(),
            name: "Renamed piano".into(),
            state: Vec::new(),
            parameters: Default::default(),
        });
        assert!(renderer.validate_offline_source_output().is_ok());
        renderer.tracks[0].source_note_seen = true;
        assert!(
            renderer
                .validate_offline_source_output()
                .unwrap_err()
                .contains("selected instrument may still be loading")
        );
        renderer.tracks[0].source_peak = 0.125;
        renderer.tracks[0].track.gain = 0.0;
        assert!(renderer.validate_offline_source_output().is_ok());
        renderer.tracks[0].source_peak = 0.0;
        renderer.tracks[0].frozen = true;
        assert!(renderer.validate_offline_source_output().is_ok());
        renderer.tracks[0].frozen = false;
        renderer.tracks[0].track.muted = true;
        assert!(renderer.validate_offline_source_output().is_ok());
        renderer.tracks[0].track.muted = false;
        let mut other = renderer.tracks[0].track.clone();
        other.id = Uuid::new_v4();
        other.plugin = None;
        other.clips.clear();
        other.solo = true;
        let mut solo_project = renderer.project.clone();
        solo_project.tracks.push(other);
        renderer.set_project(solo_project, Path::new(".")).unwrap();
        // Preserve the diagnostic source state while another track is soloed.
        renderer.tracks[0].track.plugin = Some(crate::model::PluginRef {
            path: "unused-bbc-probe.vst3".into(),
            class_id: BBC_SYMPHONY_CLASS.into(),
            name: "Renamed piano".into(),
            state: Vec::new(),
            parameters: Default::default(),
        });
        renderer.tracks[0].source_note_seen = true;
        assert!(renderer.validate_offline_source_output().is_ok());
    }

    #[test]
    #[ignore = "Requires DAW_TEST_BBC_REFERENCE pointing to an audible installed BBC Piano PluginRef JSON"]
    #[cfg(feature = "ui-screenshot")]
    fn installed_bbc_asio_stopped_and_playing_callback_continuity_silent() {
        let _native_guard = INSTALLED_VST_TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let settings_path = std::env::var_os("DAW_TEST_AUDIO_SETTINGS")
            .expect("Set DAW_TEST_AUDIO_SETTINGS to isolated saved ASIO settings");
        let reference_path = std::env::var_os("DAW_TEST_BBC_REFERENCE")
            .expect("Set DAW_TEST_BBC_REFERENCE to an installed BBC Piano reference");
        let settings_bytes = std::fs::read(&settings_path).unwrap();
        let reference_bytes = std::fs::read(&reference_path).unwrap();
        let settings: AudioSettings = serde_json::from_slice(&settings_bytes).unwrap();
        assert_eq!(settings.backend, AudioBackend::Asio);
        let reference: crate::model::PluginRef = serde_json::from_slice(&reference_bytes).unwrap();
        assert!(reference.class_id.eq_ignore_ascii_case(BBC_SYMPHONY_CLASS));
        let requested_rate = settings.sample_rate;
        let requested_buffer = settings.buffer_size;
        let mut project = Project::new();
        project.name = "Isolated silent callback continuity fixture".into();
        project.loop_region = Some([0.0, 16.0]);
        let id = project.add_track(TrackKind::Midi);
        let track = project.find_track_mut(id).unwrap();
        track.plugin = Some(reference);
        track.clips.push(crate::model::Clip::midi(
            "Synthetic piano chord",
            0.0,
            16.0,
            [48, 55, 60]
                .into_iter()
                .map(|pitch| crate::model::Note {
                    pitch,
                    velocity: 0.5,
                    start_beat: 0.0,
                    length_beats: 15.0,
                    string_position: None,
                })
                .collect(),
        ));
        let original = serde_json::to_vec(&project).unwrap();
        let engine = Engine::new(settings).unwrap();
        // Muting happens only at the final callback conversion. The real
        // sampler, ring, callback, and premute peak measurement still run.
        engine
            .shared
            .validation_silent
            .store(true, Ordering::SeqCst);
        let callback_direct_mode = !matches!(
            std::env::var("DAW_TEST_WORKER_DIRECT_MODE").as_deref(),
            Ok("false")
        );
        engine
            .shared
            .direct_monitor
            .store(callback_direct_mode, Ordering::Relaxed);
        engine.update_project(&project, Path::new("."));
        engine.flush().unwrap();
        assert!(!engine.status().monitoring_active);
        // Verify asynchronous content readiness with isolated audition notes.
        // Final output remains silent and no microphone route exists.
        let readiness_started = std::time::Instant::now();
        let mut readiness_peak = 0.0_f32;
        while readiness_peak <= 1e-5 && readiness_started.elapsed() < Duration::from_secs(6) {
            engine.note(id, 60, 0.5, true);
            for _ in 0..4 {
                thread::sleep(Duration::from_millis(100));
                readiness_peak = readiness_peak.max(engine.status().output_peak);
            }
            engine.note(id, 60, 0.0, false);
        }
        let readiness_seconds = readiness_started.elapsed().as_secs_f64();
        let actual_rate = engine.settings.sample_rate;
        let mut rows = Vec::new();
        for (phase, playing) in [("stopped", false), ("playing", true)] {
            if playing {
                engine.play();
            } else {
                engine.stop();
            }
            engine.flush().unwrap();
            thread::sleep(Duration::from_millis(500));
            let initial = engine.status();
            for counter in [
                &engine.shared.test_render_max_ns,
                &engine.shared.test_render_total_ns,
                &engine.shared.test_render_calls,
                &engine.shared.test_render_late_calls,
                &engine.shared.test_capture_max_ns,
                &engine.shared.test_capture_total_ns,
                &engine.shared.test_capture_calls,
                &engine.shared.test_callback_gap_max_ns,
                &engine.shared.test_callback_gap_calls,
                &engine.shared.test_callback_fast_calls,
            ] {
                counter.store(0, Ordering::Relaxed);
            }
            engine
                .shared
                .test_callback_gap_min_ns
                .store(u64::MAX, Ordering::Relaxed);
            let initial_frames = engine.shared.output_frames_consumed.load(Ordering::Relaxed);
            let started = std::time::Instant::now();
            let mut peak = initial.output_peak;
            let mut minimum_queue = initial.output_queue_frames;
            let mut parameter_responses = 0;
            let mut parameter_count = 0;
            let mut messages = Vec::new();
            for index in 0..50 {
                if index % 20 == 0 {
                    engine.request_parameters(id);
                }
                thread::sleep(Duration::from_millis(100));
                let status = engine.status();
                peak = peak.max(status.output_peak);
                minimum_queue = minimum_queue.min(status.output_queue_frames);
                for event in engine.events.try_iter() {
                    match event {
                        EngineEvent::Parameters { values, .. } => {
                            assert!(!values.is_empty());
                            parameter_count = values.len();
                            parameter_responses += 1;
                        }
                        EngineEvent::Message(message) => messages.push(message),
                        _ => {}
                    }
                }
            }
            let final_status = engine.status();
            let elapsed = started.elapsed().as_secs_f64();
            let frame_delta = engine
                .shared
                .output_frames_consumed
                .load(Ordering::Relaxed)
                .saturating_sub(initial_frames);
            let render_calls = engine.shared.test_render_calls.load(Ordering::Relaxed);
            let capture_calls = engine.shared.test_capture_calls.load(Ordering::Relaxed);
            let nanos_to_ms =
                |counter: &AtomicU64| counter.load(Ordering::Relaxed) as f64 / 1_000_000.0;
            rows.push(serde_json::json!({
                "phase":phase,"seconds":elapsed,
                "requested_rate":requested_rate,"sample_rate":actual_rate,
                "requested_buffer":requested_buffer,
                "callback_frames":final_status.output_buffer_frames,
                "engine_period_frames":final_status.output_engine_period,
                "queue_target_frames":final_status.output_target_frames,
                "minimum_sampled_queue_frames":minimum_queue,
                "output_frames":frame_delta,
                "callback_clock_ratio":frame_delta as f64 / elapsed / f64::from(actual_rate),
                "underruns_start":initial.underruns,"underruns_end":final_status.underruns,
                "underruns_delta":final_status.underruns.saturating_sub(initial.underruns),
                "peak":peak,"position_start_beats":initial.position_beats,
                "position_end_beats":final_status.position_beats,
                "parameter_responses":parameter_responses,"parameter_count":parameter_count,
                "render_calls":render_calls,
                "render_mean_ms":nanos_to_ms(&engine.shared.test_render_total_ns)/render_calls.max(1) as f64,
                "render_max_ms":nanos_to_ms(&engine.shared.test_render_max_ns),
                "render_late_calls":engine.shared.test_render_late_calls.load(Ordering::Relaxed),
                "capture_calls":capture_calls,
                "capture_mean_ms":nanos_to_ms(&engine.shared.test_capture_total_ns)/capture_calls.max(1) as f64,
                "capture_max_ms":nanos_to_ms(&engine.shared.test_capture_max_ns),
                "callback_gap_min_ms":nanos_to_ms(&engine.shared.test_callback_gap_min_ns),
                "callback_gap_max_ms":nanos_to_ms(&engine.shared.test_callback_gap_max_ns),
                "callback_gap_calls":engine.shared.test_callback_gap_calls.load(Ordering::Relaxed),
                "callbacks_within_100us":engine.shared.test_callback_fast_calls.load(Ordering::Relaxed),
                "engine_messages":messages,
            }));
        }
        engine.stop();
        engine.flush().unwrap();
        drop(engine);
        let report = serde_json::json!({"fixture":"installed_bbc_asio_silent", "phases":rows,
            "callback_direct_mode":callback_direct_mode,"readiness_peak":readiness_peak,
            "readiness_seconds":readiness_seconds});
        eprintln!("{report}");
        if let Some(path) = std::env::var_os("DAW_TEST_CONTINUITY_REPORT") {
            std::fs::write(path, serde_json::to_vec_pretty(&report).unwrap()).unwrap();
        }
        assert_eq!(std::fs::read(settings_path).unwrap(), settings_bytes);
        assert_eq!(std::fs::read(reference_path).unwrap(), reference_bytes);
        assert_eq!(serde_json::to_vec(&project).unwrap(), original);
        assert_eq!(
            actual_rate, requested_rate,
            "Saved sample rate changed while opening the probe"
        );
        for row in &rows {
            assert_eq!(
                row["underruns_delta"], 0,
                "Continuous backing underruns: {row}"
            );
            let ratio = row["callback_clock_ratio"].as_f64().unwrap();
            assert!(
                (0.95..1.05).contains(&ratio),
                "Driver callback clock diverged: {row}"
            );
        }
        assert!(
            rows[1]["peak"].as_f64().unwrap() > 1e-5,
            "Installed piano did not produce measurable premute audio"
        );
    }

    #[test]
    #[ignore = "Requires DAW_TEST_BBC_REFERENCE pointing to an audible installed BBC Piano PluginRef JSON"]
    fn installed_bbc_realtime_idle_and_parameter_poll_deadlines() {
        let _native_guard = INSTALLED_VST_TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let reference_path = std::env::var("DAW_TEST_BBC_REFERENCE")
            .expect("Set DAW_TEST_BBC_REFERENCE to an installed BBC Piano reference");
        let reference: crate::model::PluginRef =
            serde_json::from_slice(&std::fs::read(reference_path).unwrap()).unwrap();
        assert!(reference.class_id.eq_ignore_ascii_case(BBC_SYMPHONY_CLASS));
        let rate = 44_100;
        let mut project = Project::new();
        let id = project.add_track(TrackKind::Midi);
        project.find_track_mut(id).unwrap().plugin = Some(reference);
        let original = serde_json::to_vec(&project).unwrap();
        let started = std::time::Instant::now();
        let mut renderer = Renderer::new(project.clone(), Path::new("."), rate).unwrap();
        let load_ms = started.elapsed().as_secs_f64() * 1000.0;
        renderer.live_inputs_active = true;
        let mut output = [[0.0; 2]; BLOCK];
        let mut rows = Vec::new();
        for (phase, active, polling) in [
            ("idle", false, false),
            ("idle_parameter_poll", false, true),
            ("active", true, false),
            ("active_parameter_poll", true, true),
        ] {
            renderer.stop();
            if active {
                for note in [48, 55, 60] {
                    renderer.queue_live_note(id, note, 0.5, true);
                }
            }
            let mut query = None;
            let mut query_started = None;
            let mut query_ms = None;
            let mut parameter_count = None;
            let mut times = Vec::with_capacity(600);
            let mut peak = 0.0_f32;
            for index in 0..600 {
                if polling && index == 100 {
                    query = Some(
                        renderer.tracks[0]
                            .plugin
                            .as_ref()
                            .unwrap()
                            .request_parameters()
                            .unwrap(),
                    );
                    query_started = Some(std::time::Instant::now());
                }
                let started = std::time::Instant::now();
                renderer.render(&[], &mut output).unwrap();
                times.push(started.elapsed().as_secs_f64() * 1000.0);
                peak = peak.max(
                    output
                        .iter()
                        .flatten()
                        .copied()
                        .map(f32::abs)
                        .fold(0.0, f32::max),
                );
                if let Some(result) = query.as_ref().and_then(|query| query.try_recv().ok()) {
                    parameter_count = Some(result.unwrap().len());
                    query_ms = Some(query_started.unwrap().elapsed().as_secs_f64() * 1000.0);
                    query = None;
                }
                // Native timers/content loading receive wall time, without a
                // device, an editor, or an artificial callback-precision claim.
                thread::sleep(Duration::from_millis(2));
            }
            if let Some(query) = query {
                parameter_count = Some(
                    query
                        .recv_timeout(Duration::from_secs(10))
                        .unwrap()
                        .unwrap()
                        .len(),
                );
                query_ms = Some(query_started.unwrap().elapsed().as_secs_f64() * 1000.0);
            }
            times.sort_by(f64::total_cmp);
            let budget_ms = BLOCK as f64 / f64::from(rate) * 1000.0;
            rows.push(serde_json::json!({
                "phase": phase, "blocks": times.len(), "block_frames": BLOCK,
                "sample_rate": rate, "block_budget_ms": budget_ms,
                "p50_ms": times[times.len()/2], "p95_ms": times[times.len()*95/100],
                "p99_ms": times[times.len()*99/100], "maximum_ms": times.last().unwrap(),
                "late_blocks": times.iter().filter(|time| **time > budget_ms).count(),
                "peak":peak,"parameter_count":parameter_count,"parameter_query_ms":query_ms,
            }));
        }
        eprintln!(
            "{}",
            serde_json::json!({"fixture":"installed_bbc_no_hardware", "load_ms":load_ms, "phases":rows})
        );
        assert_eq!(serde_json::to_vec(&project).unwrap(), original);
        assert!(
            rows[2]["peak"].as_f64().unwrap() > 1e-5,
            "The loaded piano must be audible for active processing timing to be meaningful"
        );
    }

    #[test]
    #[ignore = "Requires DAW_TEST_BBC_REFERENCE pointing to an audible installed BBC Piano PluginRef JSON"]
    fn installed_bbc_offline_cache_preserves_first_attack_and_reuses_frozen_audio() {
        let _native_guard = INSTALLED_VST_TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let reference_path = std::env::var("DAW_TEST_BBC_REFERENCE")
            .expect("Set DAW_TEST_BBC_REFERENCE to an installed BBC Piano reference");
        let reference: crate::model::PluginRef =
            serde_json::from_slice(&std::fs::read(reference_path).unwrap()).unwrap();
        assert!(reference.class_id.eq_ignore_ascii_case(BBC_SYMPHONY_CLASS));
        let directory = tempfile::tempdir().unwrap();
        let (mut project, _) = native_synth_project(0.0, 2.0);
        project.tracks[0].native_instrument = None;
        project.tracks[0].plugin = Some(reference);
        let original = serde_json::to_vec(&project).unwrap();
        let cache_path = directory.path().join("bbc-piano-cache.wav");
        render_track_cache(&project, directory.path(), &cache_path, 48_000).unwrap();
        let wave = load_wave(&cache_path).unwrap();
        assert!(
            has_native_audio(&wave.samples[..12_000]),
            "Offline sample loading must complete before the first timeline attack"
        );
        assert!(wave.samples.iter().flatten().all(|value| value.is_finite()));
        assert_eq!(serde_json::to_vec(&project).unwrap(), original);
        let signature = project.render_signature(&project.tracks[0]);
        project.tracks[0].render_cache = Some(crate::model::TrackRenderCache {
            path: cache_path.to_string_lossy().into_owned(),
            signature,
            length_beats: project.beat_at_seconds(wave.duration_seconds()),
            storage: crate::cache::CacheStorage::Persistent,
        });
        let mut frozen = Renderer::new(project, directory.path(), 48_000).unwrap();
        assert!(frozen.tracks[0].frozen);
        assert!(frozen.tracks[0].plugin.is_none());
        assert_eq!(frozen.prepare_offline_sources(|| Ok(())).unwrap(), 0);
        frozen.play();
        let mut block = [[0.0; 2]; 4_096];
        frozen.render(&[], &mut block).unwrap();
        for (actual, cached) in block.iter().flatten().zip(wave.samples.iter().flatten()) {
            assert!((actual - cached).abs() < 1e-6);
        }
    }
    #[test]
    fn recording_worker_preserves_dry_frames_and_finalizes_before_barrier() {
        let directory = tempfile::tempdir().unwrap();
        let destination = directory.path().join("take.wav");
        let mut project = Project::new();
        let id = project.add_track(TrackKind::Audio);
        let track = project.find_track_mut(id).unwrap();
        track.audio_input = Some(AudioInputSource::Stereo);
        track.armed = true;
        track.gain = 0.1;
        track.pan = 1.0;
        track.muted = true;
        let shared = Arc::new(Shared::default());
        shared.running.store(true, Ordering::Relaxed);
        let (tx, rx) = unbounded();
        let (event_tx, event_rx) = unbounded();
        let (mut producer, mut consumer) = RingBuffer::new(BLOCK * 8);
        let (mut input_producer, input) = RingBuffer::new(4096);
        struct Guard {
            shared: Arc<Shared>,
            thread: Option<JoinHandle<()>>,
        }
        impl Drop for Guard {
            fn drop(&mut self) {
                self.shared.running.store(false, Ordering::Relaxed);
                if let Some(thread) = self.thread.take() {
                    thread.join().unwrap();
                }
            }
        }
        let worker_shared = shared.clone();
        let worker = thread::spawn(move || {
            render_worker(rx, event_tx, worker_shared, &mut producer, input, 48000)
        });
        let _guard = Guard {
            shared: shared.clone(),
            thread: Some(worker),
        };
        tx.send(Command::Project(project, PathBuf::from("."), 0))
            .unwrap();
        tx.send(Command::Record(id, destination.clone(), 3.0))
            .unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while !shared.recording.load(Ordering::Relaxed) {
            while consumer.pop().is_ok() {}
            assert!(
                std::time::Instant::now() < deadline,
                "Recording startup timed out"
            );
            thread::sleep(Duration::from_millis(1));
        }
        for _ in 0..4096 {
            input_producer
                .push(CapturedFrame {
                    source_key: 0,
                    samples: [0.25, -0.5],
                    at: std::time::Instant::now(),
                })
                .unwrap();
        }
        while input_producer.slots() < 4096 {
            while consumer.pop().is_ok() {}
            assert!(
                std::time::Instant::now() < deadline,
                "Input was not consumed"
            );
            thread::sleep(Duration::from_millis(1));
        }
        // The UI can finalize the writer without a command being serviced by
        // the render worker (for example while a DLL's process call is stuck).
        // An empty input ring alone does not prove that its final popped chunk
        // has been sent to the writer. Synchronize that handoff before testing
        // independent finalization, rather than racing the capture worker.
        let (drained, completion) = bounded(1);
        tx.send(Command::Barrier(drained)).unwrap();
        completion.recv_timeout(Duration::from_secs(3)).unwrap();
        disconnect_recording_writer(&shared);
        let recorded = event_rx.recv_timeout(Duration::from_secs(3)).unwrap();
        let recorded = match recorded {
            EngineEvent::RecordingComplete {
                track_id,
                start_beat,
                frames,
                ..
            } => (track_id, start_beat, frames),
            EngineEvent::Message(error) | EngineEvent::RecordingFailed { error, .. } => {
                panic!("Independent writer: {error}")
            }
            other => panic!(
                "Expected the independent disk writer to finish, received {:?}",
                std::mem::discriminant(&other)
            ),
        };
        tx.send(Command::StopRecord(std::time::Instant::now()))
            .unwrap();
        let (done, wait) = bounded(1);
        tx.send(Command::Barrier(done)).unwrap();
        wait.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(recorded, (id, 3.0, 4096));
        let spec = hound::WavReader::open(&destination).unwrap().spec();
        assert_eq!(spec.sample_format, hound::SampleFormat::Float);
        assert_eq!(spec.bits_per_sample, 32);
        let wave = load_wave(destination).unwrap();
        assert_eq!(wave.samples.len(), 4096);
        assert!(
            wave.samples.iter().all(|frame| *frame == [0.25, -0.5]),
            "Recording was altered by mixer gain, pan or mute"
        );
    }
    #[test]
    #[ignore = "Requires DAW_TEST_VST3 pointing to an installed VST3 instrument"]
    fn live_note_sounds_with_stopped_transport_and_editor_closes() {
        let _native_guard = INSTALLED_VST_TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let path = std::env::var("DAW_TEST_VST3").expect("Set DAW_TEST_VST3");
        let descriptor = crate::plugins::probe_descriptors(Path::new(&path))
            .unwrap()
            .into_iter()
            .find(PluginDescriptor::is_instrument)
            .expect("No instrument class");
        let mut project = Project::new();
        let id = project.add_track(TrackKind::Midi);
        project.find_track_mut(id).unwrap().plugin = Some(crate::model::PluginRef {
            path,
            class_id: descriptor.class_id,
            name: descriptor.name,
            state: Vec::new(),
            parameters: Default::default(),
        });
        let shared = Arc::new(Shared::default());
        shared.running.store(true, Ordering::Relaxed);
        let (tx, rx) = unbounded();
        let (event_tx, event_rx) = unbounded();
        let (mut producer, mut consumer) = RingBuffer::new(BLOCK * 8);
        let (_input, input) = RingBuffer::new(BLOCK * 8);
        let worker_shared = shared.clone();
        let worker = thread::spawn(move || {
            render_worker(rx, event_tx, worker_shared, &mut producer, input, 48000)
        });
        struct Guard {
            shared: Arc<Shared>,
            thread: Option<JoinHandle<()>>,
        }
        impl Drop for Guard {
            fn drop(&mut self) {
                self.shared.running.store(false, Ordering::Relaxed);
                if let Some(worker) = self.thread.take() {
                    let _ = finish_worker(worker, Duration::from_secs(2));
                }
            }
        }
        let mut guard = Guard {
            shared: shared.clone(),
            thread: Some(worker),
        };
        tx.send(Command::Project(project, PathBuf::from("."), 0))
            .unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(15);
        loop {
            while consumer.pop().is_ok() {}
            match event_rx.try_recv() {
                Ok(EngineEvent::InstrumentReady { track_id, .. }) if track_id == id => break,
                Ok(EngineEvent::Message(error)) => panic!("{error}"),
                _ => {}
            }
            assert!(
                std::time::Instant::now() < deadline,
                "Instrument readiness timed out"
            );
            thread::sleep(Duration::from_millis(1));
        }
        fn collect(
            consumer: &mut rtrb::Consumer<[f32; 2]>,
            events: &Receiver<EngineEvent>,
            frames: usize,
        ) -> f32 {
            let deadline = std::time::Instant::now() + Duration::from_secs(15);
            let mut count = 0;
            let mut peak = 0.0_f32;
            while count < frames {
                for event in events.try_iter() {
                    if let EngineEvent::Message(error) = event {
                        panic!("Instrument/editor worker failed during live audition: {error}");
                    }
                }
                while let Ok(frame) = consumer.pop() {
                    assert!(frame.iter().all(|sample| sample.is_finite()));
                    peak = peak.max(frame[0].abs()).max(frame[1].abs());
                    count += 1;
                }
                assert!(
                    std::time::Instant::now() < deadline,
                    "Audio output timed out"
                );
                thread::sleep(Duration::from_millis(1));
            }
            peak
        }
        assert!(collect(&mut consumer, &event_rx, 4800) < 1e-6);
        tx.send(Command::OpenEditor(id)).unwrap();
        tx.send(Command::Note(id, 60, 0.8, true)).unwrap();
        let sounding_peak = collect(&mut consumer, &event_rx, 48000);
        assert!(
            sounding_peak > 1e-5,
            "Live audition was silent while transport was stopped"
        );
        assert!(!shared.playing.load(Ordering::Relaxed));
        assert_eq!(f64::from_bits(shared.position.load(Ordering::Relaxed)), 0.0);
        tx.send(Command::Note(id, 60, 0.0, false)).unwrap();
        collect(&mut consumer, &event_rx, 240000);
        let released_peak = collect(&mut consumer, &event_rx, 9600);
        assert!(
            released_peak < sounding_peak * 0.01 + 1e-6,
            "Note-off left a sustained voice"
        );
        tx.send(Command::CloseEditor(id)).unwrap();
        tx.send(Command::Shutdown).unwrap();
        assert!(
            finish_worker(guard.thread.take().unwrap(), Duration::from_secs(2)),
            "Editor shutdown did not complete"
        );
    }
    #[test]
    #[ignore = "Requires DAW_TEST_VST3 pointing to an installed VST3 instrument"]
    fn worker_snapshot_applies_queued_parameters_and_undo_restores_initial_preset() {
        let _native_guard = INSTALLED_VST_TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let path = std::env::var("DAW_TEST_VST3").expect("Set DAW_TEST_VST3");
        let descriptor = crate::plugins::probe_descriptors(Path::new(&path))
            .unwrap()
            .into_iter()
            .find(|p| p.is_instrument())
            .unwrap();
        let native = PluginInstrument::load(&descriptor, 48000.0, BLOCK).unwrap();
        let parameters = native.parameters().unwrap();
        if let Some(first) = parameters
            .iter()
            .find(|p| p.can_automate && !p.read_only && p.step_count == 0)
        {
            eprintln!(
                "First advertised continuous parameter: {} (id {}, value {}, display {})",
                first.name, first.id, first.value, first.display
            );
        }
        // A host-derived control can advertise step_count=0. Vital's Beats Per
        // Minute is overwritten by host tempo each process block. This test
        // deliberately validates one named sound knob, not every parameter.
        let parameter = parameters
            .into_iter()
            .filter_map(|p| {
                if !p.can_automate || p.read_only || p.step_count != 0 {
                    return None;
                }
                let name = p.name.trim().to_ascii_lowercase();
                let rank = match name.as_str() {
                    "volume" | "master volume" | "output volume" => 0,
                    "gain" | "master gain" | "output gain" => 1,
                    "cutoff" | "filter cutoff" => 2,
                    _ if name.contains("cutoff") => 3,
                    _ => return None,
                };
                Some((rank, p))
            })
            .min_by_key(|(rank, _)| *rank)
            .map(|(_, p)| p)
            .expect("No representative continuous volume/gain/cutoff control");
        eprintln!(
            "Testing representative sound parameter: {} (id {}, value {})",
            parameter.name, parameter.id, parameter.value
        );
        drop(native);
        let mut initial = Project::new();
        let id = initial.add_track(TrackKind::Midi);
        initial.find_track_mut(id).unwrap().plugin = Some(crate::model::PluginRef {
            path,
            class_id: descriptor.class_id,
            name: descriptor.name,
            state: Vec::new(),
            parameters: Default::default(),
        });
        let changed = if parameter.value < 0.5 {
            (parameter.value + 0.137).min(0.95)
        } else {
            (parameter.value - 0.137).max(0.05)
        };
        let mut edited = initial.clone();
        edited
            .find_track_mut(id)
            .unwrap()
            .plugin
            .as_mut()
            .unwrap()
            .parameters
            .insert(parameter.id, changed);
        let shared = Arc::new(Shared::default());
        shared.running.store(true, Ordering::Relaxed);
        let (tx, rx) = unbounded();
        let (event_tx, event_rx) = unbounded();
        let (mut producer, mut consumer) = RingBuffer::new(BLOCK * 8);
        let (_input, input) = RingBuffer::new(BLOCK * 8);
        for _ in 0..BLOCK * 8 {
            producer.push([0.0; 2]).unwrap();
        }
        struct Guard {
            shared: Arc<Shared>,
            thread: Option<JoinHandle<()>>,
        }
        impl Drop for Guard {
            fn drop(&mut self) {
                self.shared.running.store(false, Ordering::Relaxed);
                if let Some(thread) = self.thread.take() {
                    thread.join().unwrap();
                }
            }
        }
        let worker_shared = shared.clone();
        let worker = thread::spawn(move || {
            render_worker(rx, event_tx, worker_shared, &mut producer, input, 48000)
        });
        let _guard = Guard {
            shared,
            thread: Some(worker),
        };
        tx.send(Command::Project(edited, PathBuf::from("."), 0))
            .unwrap();
        tx.send(Command::GetState).unwrap();
        let (done, completion) = bounded(1);
        tx.send(Command::Barrier(done)).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(15);
        let mut state = None;
        loop {
            // No output consumer is running. Parameters still have to reach
            // the processor before state capture when the ring fills up.
            match event_rx.try_recv() {
                Ok(EngineEvent::PluginState { state: bytes, .. }) => state = Some(bytes),
                Ok(EngineEvent::StateSnapshotComplete(result)) => {
                    result.unwrap();
                    break;
                }
                Ok(EngineEvent::Message(e)) => panic!("{e}"),
                _ => {}
            }
            assert!(std::time::Instant::now() < deadline, "Snapshot timed out");
            thread::sleep(Duration::from_millis(1));
        }
        completion.recv_timeout(Duration::from_secs(1)).unwrap();
        let restored = PluginInstrument::load(
            &crate::plugins::PluginDescriptor {
                path: PathBuf::from(&initial.tracks[0].plugin.as_ref().unwrap().path),
                class_id: initial.tracks[0].plugin.as_ref().unwrap().class_id.clone(),
                name: initial.tracks[0].plugin.as_ref().unwrap().name.clone(),
                vendor: String::new(),
                category: "Instrument".into(),
            },
            48000.0,
            BLOCK,
        )
        .unwrap();
        let mut restored = restored;
        restored.load_state(&state.unwrap()).unwrap();
        let value = restored
            .parameters()
            .unwrap()
            .into_iter()
            .find(|p| p.id == parameter.id)
            .unwrap()
            .value;
        assert!(
            (value - changed).abs() < 0.01,
            "Snapshot lost pending parameter: {value} vs {changed}"
        );
        tx.send(Command::Project(initial, PathBuf::from("."), 0))
            .unwrap();
        tx.send(Command::GetParameters(id)).unwrap();
        loop {
            while consumer.pop().is_ok() {}
            if let Ok(EngineEvent::Parameters { values, .. }) = event_rx.try_recv() {
                let value = values
                    .into_iter()
                    .find(|p| p.id == parameter.id)
                    .unwrap()
                    .value;
                assert!(
                    (value - parameter.value).abs() < 0.01,
                    "Undo restored saved edit instead of initial preset"
                );
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "Undo readback timed out"
            );
            thread::sleep(Duration::from_millis(1));
        }
    }
    #[test]
    fn reported_plugin_tails_extend_release_time_but_remain_bounded() {
        assert_eq!(bounded_tail_frames(0, 48_000), 96_000);
        assert_eq!(bounded_tail_frames(240_000, 48_000), 240_000);
        assert_eq!(bounded_tail_frames(4_800_000, 48_000), 1_440_000);
        assert_eq!(bounded_tail_frames(u32::MAX, 48_000), 1_440_000);
    }
    #[test]
    fn silence_and_transport_are_deterministic() {
        let p = Project::new();
        let mut r = Renderer::new(p, Path::new("."), 48000).unwrap();
        r.play();
        let mut samples = [[1.0; 2]; 128];
        r.render(&[], &mut samples).unwrap();
        assert!(samples.iter().all(|s| *s == [0.0; 2]));
        assert!((r.position - 128.0 * 120.0 / (60.0 * 48000.0)).abs() < 1e-9);
        r.stop();
        r.render(&[], &mut samples).unwrap();
        assert!(samples.iter().all(|s| *s == [0.0; 2]));
    }
    #[test]
    fn count_in_holds_timeline_clicks_four_beats_and_starts_backing_at_boundary() {
        let mut project = Project::new();
        project.add_track(TrackKind::Audio);
        let mut renderer = Renderer::new(project, Path::new("."), 48_000).unwrap();
        renderer.tracks[0].audio.push(AudioAsset {
            start: 0.0,
            end: 8.0,
            offset_seconds: 0.0,
            edit: Default::default(),
            wave: Arc::new(WaveData {
                samples: vec![[0.35; 2]; 96_000],
                sample_rate: 48_000,
            }),
        });
        let request = Uuid::new_v4();
        renderer.start_count_in(request, 4.0).unwrap();
        assert!(!renderer.playing);
        let mut preroll = vec![[0.0; 2]; 96_000 - 64];
        renderer.render(&[], &mut preroll).unwrap();
        assert_eq!(renderer.position, 0.0);
        assert!(renderer.count_in_beats_remaining() > 0.0);
        assert!(!renderer.playing);
        for beat in 0..4 {
            assert!(
                preroll[beat * 24_000..beat * 24_000 + 1_200]
                    .iter()
                    .any(|frame| frame[0].abs() > 0.10),
                "Click missing at beat {beat}"
            );
            assert!(
                preroll[beat * 24_000 + 1_200..((beat + 1) * 24_000).min(preroll.len())]
                    .iter()
                    .all(|frame| *frame == [0.0; 2]),
                "Backing audio leaked into count-in"
            );
        }
        let mut boundary = [[0.0; 2]; BLOCK];
        renderer.render(&[], &mut boundary).unwrap();
        assert!(boundary[..64].iter().all(|frame| *frame == [0.0; 2]));
        assert!(boundary[64..].iter().all(|frame| *frame == [0.35; 2]));
        let event = renderer.count_in_complete.as_ref().unwrap();
        assert_eq!(event.request, request);
        assert_eq!(event.offset, 64);
        assert_eq!(event.start_beat, 0.0);
        assert!(renderer.playing);
        assert!((renderer.position - 64.0 / 24_000.0).abs() < 1e-9);
        assert_eq!(renderer.count_in_beats_remaining(), 0.0);
    }

    #[test]
    fn playback_and_count_in_click_on_each_eighth_in_compound_meters() {
        for numerator in [3, 6] {
            let mut project = Project::new();
            project.time_signature = [numerator, 8];
            project.bpm = 120.0;
            let length = project.beats_per_bar();
            let mut renderer = Renderer::new(project, Path::new("."), 8000).unwrap();
            renderer.metronome = true;
            renderer.start_count_in(Uuid::new_v4(), length).unwrap();
            let mut out = vec![[0.0; 2]; 2 * usize::from(numerator) * 2000];
            renderer.render(&[], &mut out).unwrap();
            for subdivision in out.as_chunks::<2000>().0 {
                assert!(subdivision[..200].iter().any(|s| s[0].abs() > 0.05));
                assert!(subdivision[201..].iter().all(|s| s[0] == 0.0));
            }
        }
    }

    #[test]
    fn count_in_uses_meter_duration_and_fractional_tempo_sample_clock() {
        let mut project = Project::new();
        project.bpm = 137.5;
        project.time_signature = [6, 8];
        let beats = project.beats_per_bar();
        let total_frames = (beats * 60.0 * 44_100.0 / project.bpm).round() as usize;
        let frames_per_click = 30.0 * 44_100.0 / project.bpm;
        let mut renderer = Renderer::new(project, Path::new("."), 44_100).unwrap();
        renderer.seek(12.0);
        renderer.start_count_in(Uuid::new_v4(), beats).unwrap();
        let mut output = vec![[0.0; 2]; total_frames + 73];
        renderer.render(&[], &mut output).unwrap();
        for beat in 0..6 {
            let onset = (beat as f64 * frames_per_click).ceil() as usize;
            assert!(
                output[onset..onset + 1_000]
                    .iter()
                    .any(|frame| frame[0].abs() > 0.10),
                "6/8 count-in missing eighth-note click {beat}"
            );
        }
        assert!(
            output[total_frames..]
                .iter()
                .all(|frame| *frame == [0.0; 2])
        );
        assert_eq!(
            renderer.count_in_complete.as_ref().unwrap().offset,
            total_frames
        );
        assert!((renderer.position - (12.0 + 73.0 * 137.5 / (60.0 * 44_100.0))).abs() < 1e-9);
        assert!(
            !renderer.metronome,
            "Count-in must not change the saved metronome preference"
        );
    }

    #[test]
    fn count_in_cancels_on_stop_seek_play_and_replacement_project() {
        for action in 0..4 {
            let project = Project::new();
            let mut renderer = Renderer::new(project, Path::new("."), 48_000).unwrap();
            renderer.seek(8.0);
            renderer.start_count_in(Uuid::new_v4(), 4.0).unwrap();
            renderer.render(&[], &mut [[0.0; 2]; BLOCK]).unwrap();
            match action {
                0 => renderer.stop(),
                1 => renderer.seek(16.0),
                2 => renderer.play(),
                _ => renderer
                    .set_project(Project::new(), Path::new("."))
                    .unwrap(),
            }
            assert!(renderer.count_in.is_none());
            assert_eq!(renderer.click_left, 0);
            renderer.render(&[], &mut [[0.0; 2]; BLOCK]).unwrap();
            assert!(
                renderer.count_in_complete.is_none(),
                "Cancelled preroll emitted a completion"
            );
        }
        let mut renderer = Renderer::new(Project::new(), Path::new("."), 48_000).unwrap();
        for invalid in [0.0, -1.0, f64::NAN, f64::INFINITY, 65.0] {
            assert!(renderer.start_count_in(Uuid::new_v4(), invalid).is_err());
            assert!(renderer.count_in.is_none());
        }
    }

    #[test]
    fn wav_count_in_captures_at_the_audible_boundary_without_a_ui_record_command() {
        let directory = tempfile::tempdir().unwrap();
        let destination = directory.path().join("count-in.wav");
        let shared = Arc::new(Shared::default());
        shared.running.store(true, Ordering::Relaxed);
        let (tx, rx) = unbounded();
        let (event_tx, event_rx) = unbounded();
        let (mut producer, mut consumer) = RingBuffer::new(BLOCK * 8);
        let (mut input_producer, input) = RingBuffer::new(BLOCK * 8);
        let worker_shared = shared.clone();
        let worker = thread::spawn(move || {
            render_worker(rx, event_tx, worker_shared, &mut producer, input, 1_000)
        });
        let request = Uuid::new_v4();
        let track = Uuid::new_v4();
        tx.send(Command::Seek(8.0)).unwrap();
        tx.send(Command::CountInRecord {
            request,
            beats: 4.0,
            track,
            path: destination.clone(),
            start: 8.0,
        })
        .unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        let boundary = loop {
            while consumer.pop().is_ok() {}
            match event_rx.try_recv() {
                Ok(EngineEvent::CountInComplete {
                    request: completed,
                    start_beat,
                    at,
                }) => {
                    assert_eq!(completed, request);
                    assert_eq!(start_beat, 8.0);
                    break at;
                }
                Ok(EngineEvent::Message(error) | EngineEvent::CountInFailed { error, .. }) => {
                    panic!("{error}")
                }
                _ => {}
            }
            assert!(
                std::time::Instant::now() < deadline,
                "Count-in did not complete"
            );
            thread::sleep(Duration::from_millis(1));
        };
        // A delayed input callback may contain samples on both sides of the
        // boundary. The pre-roll samples must never appear in the saved take.
        for index in 0..8 {
            let at = if index < 3 {
                boundary - Duration::from_nanos(1)
            } else {
                boundary + Duration::from_millis(index - 3)
            };
            input_producer
                .push(CapturedFrame {
                    source_key: 0,
                    samples: [index as f32 / 10.0, -0.5],
                    at,
                })
                .unwrap();
        }
        while input_producer.slots() < BLOCK * 8 {
            while consumer.pop().is_ok() {}
            assert!(
                std::time::Instant::now() < deadline,
                "Input did not reach the prepared writer"
            );
            thread::sleep(Duration::from_millis(1));
        }
        tx.send(Command::Stop).unwrap();
        let (done, wait) = bounded(1);
        tx.send(Command::Barrier(done)).unwrap();
        wait.recv_timeout(Duration::from_secs(3)).unwrap();
        tx.send(Command::Shutdown).unwrap();
        assert!(finish_worker(worker, Duration::from_secs(2)));
        let saved = load_wave(destination).unwrap();
        assert_eq!(saved.samples.len(), 5);
        assert_eq!(saved.samples[0], [0.3, -0.5]);
        assert_eq!(saved.samples[4], [0.7, -0.5]);
        assert!(event_rx.try_iter().any(|event| matches!(
            event,
            EngineEvent::RecordingComplete {
                start_beat: 8.0,
                frames: 5,
                ..
            }
        )));
    }

    #[test]
    fn wav_count_in_writer_failure_reports_the_matching_request() {
        let directory = tempfile::tempdir().unwrap();
        let shared = Arc::new(Shared::default());
        shared.running.store(true, Ordering::Relaxed);
        let (tx, rx) = unbounded();
        let (event_tx, event_rx) = unbounded();
        let (mut producer, _consumer) = RingBuffer::new(BLOCK);
        let (_input_producer, input) = RingBuffer::new(BLOCK);
        let worker_shared = shared.clone();
        let worker = thread::spawn(move || {
            render_worker(rx, event_tx, worker_shared, &mut producer, input, 48_000)
        });
        let request = Uuid::new_v4();
        tx.send(Command::CountInRecord {
            request,
            beats: 4.0,
            track: Uuid::new_v4(),
            path: directory.path().join("missing/take.wav"),
            start: 0.0,
        })
        .unwrap();
        let event = event_rx.recv_timeout(Duration::from_secs(3)).unwrap();
        shared.running.store(false, Ordering::Relaxed);
        assert!(finish_worker(worker, Duration::from_secs(2)));
        assert!(
            matches!(event, EngineEvent::CountInFailed { request: failed, .. } if failed == request)
        );
        assert!(!shared.recording.load(Ordering::Relaxed));
    }

    #[test]
    fn input_overrun_during_wav_count_in_cancels_the_request_and_finalizes_the_empty_writer() {
        let directory = tempfile::tempdir().unwrap();
        let shared = Arc::new(Shared::default());
        shared.running.store(true, Ordering::Relaxed);
        let (tx, rx) = unbounded();
        let (event_tx, event_rx) = unbounded();
        let (mut producer, _consumer) = RingBuffer::new(BLOCK);
        let (_input_producer, input) = RingBuffer::new(BLOCK);
        let worker_shared = shared.clone();
        let worker = thread::spawn(move || {
            render_worker(rx, event_tx, worker_shared, &mut producer, input, 48_000)
        });
        let request = Uuid::new_v4();
        tx.send(Command::CountInRecord {
            request,
            beats: 4.0,
            track: Uuid::new_v4(),
            path: directory.path().join("preroll.wav"),
            start: 0.0,
        })
        .unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        while !shared.recording.load(Ordering::Relaxed) {
            assert!(std::time::Instant::now() < deadline);
            thread::sleep(Duration::from_millis(1));
        }
        shared.input_drops.store(1, Ordering::Relaxed);
        let mut failed = false;
        while !failed {
            match event_rx.recv_timeout(Duration::from_secs(3)).unwrap() {
                EngineEvent::CountInFailed { request: id, .. } => {
                    assert_eq!(id, request);
                    failed = true;
                }
                EngineEvent::CountInComplete { .. } => {
                    panic!("Failed count-in must not start recording")
                }
                _ => {}
            }
        }
        shared.running.store(false, Ordering::Relaxed);
        assert!(finish_worker(worker, Duration::from_secs(2)));
        assert!(!shared.recording.load(Ordering::Relaxed));
        assert_eq!(
            f64::from_bits(shared.count_in_beats_remaining.load(Ordering::Relaxed)),
            0.0
        );
        assert!(
            load_wave(directory.path().join("preroll.wav"))
                .unwrap()
                .samples
                .is_empty()
        );
    }

    #[test]
    fn audible_transport_includes_ring_and_device_latency_at_the_recording_boundary() {
        // 0.1 beat in the ring + 0.2 beat in the output device: the rendered
        // position can lead the note heard by the performer by 0.3 beat.
        let beat = audible_position(
            8.3,
            2400,
            Duration::from_millis(100),
            &TempoTimeline::new(120.0, &[]).unwrap(),
            48_000,
        );
        assert!((beat - 8.0).abs() < 1e-9);
        assert_eq!(
            audible_position(
                0.0,
                2400,
                Duration::from_millis(100),
                &TempoTimeline::new(120.0, &[]).unwrap(),
                48_000
            ),
            0.0
        );
    }

    #[test]
    fn loop_wraps_without_advancing_past_region() {
        let mut p = Project::new();
        p.loop_region = Some([0.0, 0.01]);
        let mut r = Renderer::new(p, Path::new("."), 48000).unwrap();
        r.play();
        let mut samples = [[0.0; 2]; 512];
        r.render(&[], &mut samples).unwrap();
        assert!(r.position <= 0.011);
    }

    #[test]
    fn clip_edits_preserve_pending_live_note_pairs_and_paused_chase() {
        let mut project = Project::new();
        let id = project.add_track(TrackKind::Midi);
        project
            .find_track_mut(id)
            .unwrap()
            .clips
            .push(crate::model::Clip::midi(
                "Edit",
                0.0,
                4.0,
                vec![crate::model::Note {
                    string_position: None,
                    pitch: 60,
                    start_beat: 0.0,
                    length_beats: 4.0,
                    velocity: 0.3,
                }],
            ));
        let mut renderer = Renderer::new(project.clone(), Path::new("."), 48_000).unwrap();
        renderer.queue_live_note(id, 60, 0.3, true);
        renderer.queue_live_note(id, 60, 0.0, false);
        if let ClipContent::Midi { notes } = &mut project.tracks[0].clips[0].content {
            notes[0].pitch = 64;
        }
        renderer.set_project(project, Path::new(".")).unwrap();
        assert_eq!(
            renderer.tracks[0].pending.len(),
            2,
            "Clip edits erased live note events"
        );
        assert!(renderer.tracks[0].pending[0].0.on);
        assert!(!renderer.tracks[0].pending[1].0.on);
        assert!(
            renderer.tracks[0]
                .pending
                .iter()
                .all(|event| event.1 >= LIVE_NOTE_BASE)
        );
        renderer.seek(2.0);
        assert!(renderer.tracks[0].pending.is_empty());
        renderer.render(&[], &mut [[0.0; 2]; BLOCK]).unwrap();
        assert!(
            renderer.chase,
            "Paused rendering consumed seek chase before playback"
        );
        assert!(renderer.tracks[0].needs_chase);
        renderer.play();
        renderer.render(&[], &mut [[0.0; 2]; BLOCK]).unwrap();
        assert!(!renderer.chase);
        assert!(!renderer.tracks[0].needs_chase);
    }

    #[test]
    fn moving_one_timeline_note_does_not_retrigger_the_rest_of_a_chord() {
        let mut project = Project::new();
        let id = project.add_track(TrackKind::Midi);
        project
            .find_track_mut(id)
            .unwrap()
            .clips
            .push(crate::model::Clip::midi(
                "Chord",
                0.0,
                8.0,
                [60, 64, 67]
                    .into_iter()
                    .map(|pitch| crate::model::Note {
                        string_position: None,
                        pitch,
                        start_beat: 0.0,
                        length_beats: 8.0,
                        velocity: 0.4,
                    })
                    .collect(),
            ));
        let mut renderer = Renderer::new(project.clone(), Path::new("."), 48_000).unwrap();
        renderer.play();
        renderer.render(&[], &mut [[0.0; 2]; BLOCK]).unwrap();
        if let ClipContent::Midi { notes } = &mut project.tracks[0].clips[0].content {
            notes[1].pitch = 65;
        }
        renderer
            .set_project(project.clone(), Path::new("."))
            .unwrap();
        assert_eq!(
            renderer.tracks[0].chase_voices,
            Some(std::collections::HashSet::from([1]))
        );
        // Multiple mouse moves may be drained before the next process block.
        if let ClipContent::Midi { notes } = &mut project.tracks[0].clips[0].content {
            notes[1].pitch = 66;
        }
        renderer.set_project(project, Path::new(".")).unwrap();
        assert_eq!(
            renderer.tracks[0].chase_voices,
            Some(std::collections::HashSet::from([1]))
        );
        renderer.render(&[], &mut [[0.0; 2]; BLOCK]).unwrap();
        assert!(!renderer.tracks[0].needs_chase);
        assert!(renderer.tracks[0].chase_voices.is_none());
    }

    #[test]
    fn midi_record_filter_silences_previous_cached_takes_without_muting_other_tracks() {
        let mut project = Project::new();
        let a = project.add_track(TrackKind::Midi);
        let b = project.add_track(TrackKind::Midi);
        let backing = project.add_track(TrackKind::Audio);
        let mut renderer = Renderer::new(project.clone(), Path::new("."), 48_000).unwrap();
        for (index, amplitude) in [0.25, 0.35, 0.1].into_iter().enumerate() {
            renderer.tracks[index].audio.push(AudioAsset {
                start: 0.0,
                end: 8.0,
                offset_seconds: 0.0,
                edit: Default::default(),
                wave: Arc::new(WaveData {
                    samples: vec![[amplitude; 2]; 48_000],
                    sample_rate: 48_000,
                }),
            });
        }
        renderer.set_midi_recording_tracks(HashSet::from([a, b]));
        renderer.queue_live_note(a, 60, 0.4, true);
        renderer.queue_live_note(b, 60, 0.4, true);
        assert!(
            renderer.tracks[..2]
                .iter()
                .all(|track| track.pending.len() == 1)
        );
        renderer.play();
        let mut frames = [[0.0; 2]; BLOCK];
        renderer.render(&[], &mut frames).unwrap();
        assert!(frames.iter().all(|frame| (frame[0] - 0.1).abs() < 1e-6));
        assert!(renderer.tracks[..2].iter().all(|track| track.needs_chase));
        assert!(!renderer.midi_recording_tracks.contains(&backing));
        renderer.set_midi_recording_tracks(HashSet::new());
        renderer.render(&[], &mut frames).unwrap();
        assert!(frames.iter().all(|frame| (frame[0] - 0.7).abs() < 1e-6));
        renderer.set_midi_recording_tracks(HashSet::from([a, b]));
        renderer.stop();
        assert!(renderer.midi_recording_tracks.is_empty());
        renderer.set_midi_recording_tracks(HashSet::from([a, b]));
        project.id = Uuid::new_v4();
        renderer.set_project(project, Path::new(".")).unwrap();
        assert!(renderer.midi_recording_tracks.is_empty());
    }

    #[test]
    #[ignore = "Requires DAW_TEST_VST3 installed instrument"]
    fn midi_replace_recording_mutes_sequence_but_live_controller_remains_audible() {
        let (project, id) = installed_voice_project();
        let mut renderer = Renderer::new(project, Path::new("."), 48_000).unwrap();
        renderer.set_midi_recording_tracks(HashSet::from([id]));
        renderer.play();
        let mut silent_peak = 0.0_f32;
        let mut frames = [[0.0; 2]; BLOCK];
        for _ in 0..100 {
            renderer.render(&[], &mut frames).unwrap();
            silent_peak = frames
                .iter()
                .flatten()
                .map(|v| v.abs())
                .fold(silent_peak, f32::max);
        }
        assert!(
            silent_peak < 0.0001,
            "Old sequence played during replacement recording: {silent_peak}"
        );
        renderer.queue_live_note(id, 67, 0.35, true);
        let mut live_peak = 0.0_f32;
        for _ in 0..100 {
            renderer.render(&[], &mut frames).unwrap();
            live_peak = frames
                .iter()
                .flatten()
                .map(|v| v.abs())
                .fold(live_peak, f32::max);
        }
        assert!(
            live_peak > 0.001,
            "Live controller was suppressed with the sequence: {live_peak}"
        );
        renderer.queue_live_note(id, 67, 0.0, false);
        renderer.stop();
        assert!(renderer.midi_recording_tracks.is_empty());
    }

    fn installed_voice_project() -> (Project, Uuid) {
        let path = std::env::var("DAW_TEST_VST3").expect("Set DAW_TEST_VST3");
        let descriptor = crate::plugins::probe_descriptors(Path::new(&path))
            .unwrap()
            .into_iter()
            .find(PluginDescriptor::is_instrument)
            .expect("No instrument class");
        let mut project = Project::new();
        let id = project.add_track(TrackKind::Midi);
        let track = project.find_track_mut(id).unwrap();
        track.plugin = Some(crate::model::PluginRef {
            path,
            class_id: descriptor.class_id,
            name: descriptor.name,
            state: Vec::new(),
            parameters: Default::default(),
        });
        track.clips.push(crate::model::Clip::midi(
            "Held note",
            0.0,
            8.0,
            vec![crate::model::Note {
                string_position: None,
                pitch: 60,
                start_beat: 0.0,
                length_beats: 8.0,
                velocity: 0.35,
            }],
        ));
        (project, id)
    }

    fn signal_peak(frames: &[[f32; 2]]) -> f32 {
        frames.iter().flatten().fold(0.0_f32, |peak, value| {
            assert!(value.is_finite(), "VST emitted a non-finite sample");
            peak.max(value.abs())
        })
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "Requires DAW_TEST_VST3 pointing to Noctave Piano"]
    fn piano_manual_sustain_survives_transport_and_live_midi() {
        let _native_guard = INSTALLED_VST_TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let (mut project, id) = installed_voice_project();
        let track = project.find_track_mut(id).unwrap();
        assert_eq!(track.plugin.as_ref().unwrap().name, "Noctave Piano");
        track.clips[0].midi_controls = vec![
            MidiControlPoint {
                beat: 2.0,
                control: MidiControl::Sustain(127),
            },
            MidiControlPoint {
                beat: 3.0,
                control: MidiControl::Sustain(0),
            },
        ];
        let mut renderer = Renderer::new(project, Path::new("."), 48_000).unwrap();
        let plugin = renderer.tracks[0].plugin.as_mut().unwrap();
        plugin.open_hidden_editor().unwrap();
        assert!(plugin.editor_is_open());
        let pedal = plugin
            .parameters()
            .unwrap()
            .into_iter()
            .find(|parameter| parameter.name == "Sustain Pedal")
            .expect("Noctave Piano should expose its manual sustain parameter");
        let assert_pedal = |renderer: &Renderer, step| {
            let parameters = renderer.tracks[0]
                .plugin
                .as_ref()
                .unwrap()
                .parameters()
                .unwrap();
            let value = parameters
                .iter()
                .find(|parameter| parameter.id == pedal.id)
                .unwrap()
                .value;
            assert_eq!(value, 0.75, "{step} changed manual sustain");
        };
        plugin.set_parameter(pedal.id, 0.75).unwrap();
        plugin.close_editor();
        assert!(!plugin.editor_is_open());

        let mut output = [[0.0; 2]; BLOCK];
        renderer.seek(0.0);
        renderer.play();
        renderer.render(&[], &mut output).unwrap();
        assert_pedal(&renderer, "Play");
        for beat in [2.5, 3.5] {
            renderer.seek(beat);
            renderer.render(&[], &mut output).unwrap();
            assert_pedal(&renderer, "Recorded pedal chase");
        }

        renderer.start_count_in(Uuid::new_v4(), 1.0).unwrap();
        renderer.render(&[], &mut output).unwrap();
        assert_pedal(&renderer, "Recording count-in");
        renderer.set_midi_recording_tracks(HashSet::from([id]));
        renderer.play();
        renderer.control_change(id, 64, 127);
        renderer.queue_live_note(id, 60, 0.8, true);
        renderer.render(&[], &mut output).unwrap();
        assert_pedal(&renderer, "Live pedal down");
        renderer.queue_live_note(id, 60, 0.0, false);
        renderer.control_change(id, 64, 0);
        renderer.render(&[], &mut output).unwrap();
        assert_pedal(&renderer, "Live pedal up");
        renderer.stop();
        renderer.render(&[], &mut output).unwrap();
        assert_pedal(&renderer, "Stop");

        let plugin = renderer.tracks[0].plugin.as_mut().unwrap();
        plugin.flush_pending_parameters().unwrap();
        let saved = plugin.save_state().unwrap();
        let mut project = renderer.project.clone();
        project.find_track_mut(id).unwrap().plugin.as_mut().unwrap().state = saved;
        drop(renderer);
        let reopened = Renderer::new(project, Path::new("."), 48_000).unwrap();
        assert_pedal(&reopened, "Project reopen");
    }

    #[test]
    #[ignore = "Requires DAW_TEST_VST3 pointing to an installed VST3 instrument"]
    fn stopping_playback_releases_notes_without_a_volume_spike() {
        let _native_guard = INSTALLED_VST_TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let (project, _) = installed_voice_project();
        let mut renderer = Renderer::new(project, Path::new("."), 48_000).unwrap();
        renderer.limit_output = false;
        let plugin = renderer.tracks[0].plugin.as_mut().unwrap();
        let volume = plugin
            .parameters()
            .unwrap()
            .into_iter()
            .find(|parameter| {
                !parameter.read_only
                    && matches!(
                        parameter.name.trim().to_ascii_lowercase().as_str(),
                        "volume"
                            | "master volume"
                            | "output volume"
                            | "vol"
                            | "gain"
                            | "master gain"
                            | "output gain"
                            | "output"
                    )
            })
            .expect("No representative volume/gain parameter");
        plugin.set_parameter(volume.id, 0.18).unwrap();
        plugin.control_change(11, 24).unwrap();
        plugin.control_change(64, 127).unwrap();
        renderer.play();
        let mut samples = vec![[0.0; 2]; 48_000];
        renderer.render(&[], &mut samples).unwrap();
        let playing_peak = signal_peak(&samples[24_000..]);
        assert!(playing_peak > 1e-5, "Instrument did not sound");
        renderer.stop();
        renderer.render(&[], &mut samples).unwrap();
        let stop_peak = signal_peak(&samples);
        let restored_volume = renderer.tracks[0]
            .plugin
            .as_ref()
            .unwrap()
            .parameters()
            .unwrap()
            .into_iter()
            .find(|parameter| parameter.id == volume.id)
            .unwrap()
            .value;
        assert!(
            (restored_volume - 0.18).abs() < 0.01,
            "Stop reset the edited volume to {restored_volume}"
        );
        eprintln!("Playback peak {playing_peak}, release peak {stop_peak}");
        assert!(
            stop_peak <= playing_peak * 1.25 + 1e-5,
            "Stop raised the last voice: playing {playing_peak}, stopped {stop_peak}"
        );
        let stopped_position = renderer.position;
        renderer.render(&[], &mut samples).unwrap();
        renderer.render(&[], &mut samples).unwrap();
        renderer.render(&[], &mut samples).unwrap();
        assert_eq!(renderer.position, stopped_position);
        assert!(
            signal_peak(&samples) < playing_peak * 0.01 + 1e-5,
            "Stopped voice did not release"
        );
    }

    #[test]
    #[ignore = "Requires DAW_TEST_VST3 pointing to an installed VST3 instrument"]
    fn clip_edits_and_repeated_live_notes_do_not_stack_or_erase_audition_voices() {
        let _native_guard = INSTALLED_VST_TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let (mut project, id) = installed_voice_project();
        let mut renderer = Renderer::new(project.clone(), Path::new("."), 48_000).unwrap();
        renderer.limit_output = false;
        renderer.queue_live_note(id, 60, 0.35, true);
        // Inspect within one second: Dexed's initial preset naturally decays
        // while a key is still held, independent of any project edits.
        let mut samples = vec![[0.0; 2]; 9_600];
        renderer.render(&[], &mut samples).unwrap();
        let held_peak = signal_peak(&samples);
        assert!(held_peak > 1e-5, "Audition was silent");
        for pitch in [61, 64, 67, 62] {
            if let ClipContent::Midi { notes } = &mut project.tracks[0].clips[0].content {
                notes[0].pitch = pitch;
            }
            renderer
                .set_project(project.clone(), Path::new("."))
                .unwrap();
            renderer.render(&[], &mut samples).unwrap();
            assert!(
                signal_peak(&samples) > held_peak * 0.1,
                "Clip edit killed the independently held live voice: {} versus {held_peak} at pitch {pitch}",
                signal_peak(&samples)
            );
        }
        let mut retrigger_peak = 0.0_f32;
        let mut short = vec![[0.0; 2]; 2_880]; // Same 60 ms pace as UI preview.
        for _ in 0..48 {
            renderer.queue_live_note(id, 60, 0.35, true);
            renderer.render(&[], &mut short).unwrap();
            retrigger_peak = retrigger_peak.max(signal_peak(&short));
        }
        eprintln!("Single voice peak {held_peak}, 48 retriggers peak {retrigger_peak}");
        assert!(
            retrigger_peak <= held_peak * 2.5 + 1e-5,
            "Repeated note-ons accumulated voices: {retrigger_peak} vs {held_peak}"
        );
        renderer.queue_live_note(id, 60, 0.0, false);
        let mut samples = vec![[0.0; 2]; 48_000];
        for _ in 0..5 {
            renderer.render(&[], &mut samples).unwrap();
        }
        assert!(
            signal_peak(&samples) < held_peak * 0.01 + 1e-5,
            "Last note-off left a stuck live voice"
        );
    }

    #[test]
    fn renderer_tracks_and_buses_publish_lock_free_stereo_meter_peaks() {
        let mut project = Project::new();
        let active_id = project.add_track(TrackKind::Midi);
        let muted_id = project.add_track(TrackKind::Midi);
        {
            let active = project.find_track_mut(active_id).unwrap();
            active.native_instrument = Some(crate::synth::NativeInstrument::Synth(Default::default()));
            active.pan = -1.0; // hard left to verify stereo balance
            active.clips.push(crate::model::Clip::midi(
                "Note",
                0.0,
                2.0,
                vec![crate::model::Note {
                    pitch: 60,
                    start_beat: 0.0,
                    length_beats: 1.5,
                    velocity: 0.9,
                    string_position: None,
                }],
            ));
        }
        {
            let muted = project.find_track_mut(muted_id).unwrap();
            muted.native_instrument = Some(crate::synth::NativeInstrument::Synth(Default::default()));
            muted.muted = true;
            muted.clips.push(crate::model::Clip::midi(
                "Muted",
                0.0,
                2.0,
                vec![crate::model::Note {
                    pitch: 64,
                    start_beat: 0.0,
                    length_beats: 1.5,
                    velocity: 0.9,
                    string_position: None,
                }],
            ));
        }
        let bus_id = crate::routing::add_bus(&mut project, "Synth Bus").unwrap();
        crate::routing::set_track_output(&mut project, active_id, crate::routing::RoutingDestination::Bus(bus_id)).unwrap();

        let mut renderer = Renderer::new(project, Path::new("."), 48_000).unwrap();
        renderer.play();
        let mut out = vec![[0.0; 2]; 1024];
        renderer.render(&[], &mut out).unwrap();

        let [al, ar] = renderer.track_meter_peak(active_id).expect("active track peak");
        assert!(al > 0.05 && ar < 0.001, "expected hard-left track peak, got [{al}, {ar}]");
        let [ml, mr] = renderer.track_meter_peak(muted_id).expect("muted track peak");
        assert_eq!([ml, mr], [0.0, 0.0]);
        let [bl, br] = renderer.bus_meter_peak(bus_id).expect("bus peak");
        assert!(bl > 0.05 && br < 0.001, "expected hard-left bus peak, got [{bl}, {br}]");

        let shared = Shared::default();
        renderer.publish_channel_meters(&shared);
        assert!(shared.channel_meters_active.load(Ordering::Acquire));
        let loaded: HashMap<Uuid, [f32; 2]> = shared
            .track_meters
            .0
            .iter()
            .chain(shared.bus_meters.0.iter())
            .filter_map(AtomicMeterSlot::load)
            .collect();
        assert_eq!(loaded.get(&active_id), Some(&[al, ar]));
        assert_eq!(loaded.get(&muted_id), Some(&[0.0, 0.0]));
        assert_eq!(loaded.get(&bus_id), Some(&[bl, br]));

        // Stopping & panicking clears meter peaks cleanly back to zero.
        renderer.panic();
        renderer.publish_channel_meters(&shared);
        assert_eq!(renderer.track_meter_peak(active_id), Some([0.0, 0.0]));
        assert_eq!(renderer.bus_meter_peak(bus_id), Some([0.0, 0.0]));
    }

    #[test]
    fn automation_lanes_modulate_volume_pan_send_and_fx_mix_cleanly() {
        let mut project = Project::new();
        project.bpm = 120.0;
        let track_id = project.add_track(TrackKind::Midi);
        let fx = crate::effects::AudioEffect {
            id: Uuid::new_v4(),
            enabled: true,
            settings: crate::effects::EffectSettings::Gain { gain_db: 12.0 },
        };
        let fx_id = fx.id;
        let bus_id = crate::routing::add_bus(&mut project, "Verb Bus").unwrap();
        crate::routing::add_send(&mut project, MixerNode::Track(track_id), bus_id).unwrap();

        {
            let track = project.find_track_mut(track_id).unwrap();
            track.native_instrument = Some(crate::synth::NativeInstrument::Synth(Default::default()));
            track.effects.push(fx);
            track.clips.push(crate::model::Clip::midi(
                "Note",
                0.0,
                4.0,
                vec![crate::model::Note {
                    pitch: 60,
                    start_beat: 0.0,
                    length_beats: 4.0,
                    velocity: 0.85,
                    string_position: None,
                }],
            ));
            // Beat 0 -> 1: volume fades from 0.0 (silent) up to 1.0
            let mut vol_lane = crate::automation::AutomationLane::new(
                crate::automation::AutomationTarget::Volume,
            );
            vol_lane.insert_or_update_point(
                0.0,
                0.0,
                crate::automation::AutomationCurve::Step,
                None,
            );
            vol_lane.insert_or_update_point(
                1.0,
                1.0,
                crate::automation::AutomationCurve::Linear,
                None,
            );
            // At beat 1, pan is hard right (+1.0), so L channel drops while R channel plays.
            let mut pan_lane = crate::automation::AutomationLane::new(
                crate::automation::AutomationTarget::Pan,
            );
            pan_lane.insert_or_update_point(
                1.0,
                1.0,
                crate::automation::AutomationCurve::Step,
                None,
            );
            // FX Mix: 0% wet at beat 0..2, 100% wet at beat 2+ (+12 dB utility gain)
            let mut fx_lane = crate::automation::AutomationLane::new(
                crate::automation::AutomationTarget::FxMix { effect: fx_id },
            );
            fx_lane.insert_or_update_point(
                0.0,
                0.0,
                crate::automation::AutomationCurve::Step,
                None,
            );
            fx_lane.insert_or_update_point(
                2.0,
                1.0,
                crate::automation::AutomationCurve::Step,
                None,
            );
            // Send gain to bus: 0.0 until beat 1.0, 1.0 thereafter
            let mut send_lane = crate::automation::AutomationLane::new(
                crate::automation::AutomationTarget::Send { bus: bus_id },
            );
            send_lane.insert_or_update_point(
                0.0,
                0.0,
                crate::automation::AutomationCurve::Step,
                None,
            );
            send_lane.insert_or_update_point(
                1.0,
                1.0,
                crate::automation::AutomationCurve::Step,
                None,
            );
            track.automation = vec![vol_lane, pan_lane, fx_lane, send_lane];
        }

        let mut renderer = Renderer::new(project, Path::new("."), 8_000).unwrap();
        renderer.play();

        // Beat 0.0..0.5 (4000 frames @ 8kHz, 120 BPM = 2 beats/sec -> 0.5 beat = 2000 frames)
        let mut early = vec![[0.0; 2]; 2_000];
        renderer.render(&[], &mut early).unwrap();
        let early_peak = early
            .iter()
            .flatten()
            .fold(0.0_f32, |a, b| a.max(b.abs()));
        assert!(early_peak < 1e-4, "expected silent beat 0..0.5 under 0.0 volume step, got {early_peak}");
        assert_eq!(renderer.bus_meter_peak(bus_id), Some([0.0, 0.0]));

        // Advance to beat 1.0 (another 2000 frames)
        let mut ramp = vec![[0.0; 2]; 2_000];
        renderer.render(&[], &mut ramp).unwrap();

        // Render beats 1.0..1.5 (pan = +1.0 hard right, track output audible + send audible)
        let mut pan_right = vec![[0.0; 2]; 2_000];
        renderer.render(&[], &mut pan_right).unwrap();
        let (peak_l, peak_r) = pan_right.iter().fold((0.0_f32, 0.0_f32), |(l, r), f| {
            (l.max(f[0].abs()), r.max(f[1].abs()))
        });
        assert!(peak_r > 0.05 && peak_r > peak_l * 3.0, "expected right-dominant signal at beat 1, got L={peak_l}, R={peak_r}");
        let bus_peak = renderer.bus_meter_peak(bus_id).unwrap();
        assert!(
            bus_peak[1] > 0.01 && bus_peak[0] < 1e-4,
            "expected right-only automated send signal on bus after beat 1, got {bus_peak:?}"
        );

        // Render beats 2.0..2.5 where FXMix switches from 0.0 (dry) to 1.0 (+12 dB wet)
        let mut pre_fx = vec![[0.0; 2]; 2_000];
        renderer.render(&[], &mut pre_fx).unwrap();
        let mut wet_fx = vec![[0.0; 2]; 2_000];
        renderer.render(&[], &mut wet_fx).unwrap();
        let dry_r = pre_fx.iter().fold(0.0_f32, |m, f| m.max(f[1].abs()));
        let wet_r = wet_fx.iter().fold(0.0_f32, |m, f| m.max(f[1].abs()));
        assert!(wet_r > dry_r * 1.8, "expected +12 dB FXMix wet boost after beat 2: dry={dry_r}, wet={wet_r}");
    }

    #[test]
    fn renderer_plays_mixed_frozen_region_cache_and_live_midi_clip() {
        let dir = tempfile::tempdir().unwrap();
        let (mut project, track_id) = native_synth_project(0.0, 1.0);
        let clip1_id = project.tracks[0].clips[0].id;
        // Second MIDI clip at beat 2..3 (will remain live while clip1 at 0..1 is frozen,
        // and also verify offline region render works at start_beat = 2.0 > 0).
        let mut clip2 = project.tracks[0].clips[0].clone();
        clip2.id = Uuid::new_v4();
        clip2.start_beat = 2.0;
        clip2.length_beats = 1.0;
        let clip2_id = clip2.id;
        project.tracks[0].clips.push(clip2);

        let sliced1 = project
            .slice_project_for_region(
                track_id,
                crate::model::RegionCacheKind::Clip,
                clip1_id,
                0.0,
                1.0,
            )
            .unwrap();
        let wav1_rel = format!("cache/{clip1_id}.wav");
        let wav1_path = dir.path().join(&wav1_rel);
        std::fs::create_dir_all(wav1_path.parent().unwrap()).unwrap();
        let cancelled = AtomicBool::new(false);
        let render_end1 = render_region_cache_with_cancel(
            &sliced1,
            dir.path(),
            &wav1_path,
            0.0,
            1.0,
            8_000,
            &cancelled,
        )
        .unwrap();
        assert!(render_end1 >= 1.0);

        let sig1 = project.region_render_signature(
            project.find_track(track_id).unwrap(),
            crate::model::RegionCacheKind::Clip,
            clip1_id,
            0.0,
            1.0,
        );
        project.tracks[0]
            .region_caches
            .push(crate::model::RegionRenderCache {
                id: Uuid::new_v4(),
                kind: crate::model::RegionCacheKind::Clip,
                region_id: clip1_id,
                path: wav1_rel,
                signature: sig1,
                start_beat: 0.0,
                end_beat: 1.0,
                render_end_beat: render_end1,
                storage: crate::cache::CacheStorage::Persistent,
            });

        // Mixed state: clip1 frozen audio + clip2 live MIDI events only.
        let mut renderer = Renderer::new(project.clone(), dir.path(), 8_000).unwrap();
        assert!(!renderer.tracks[0].frozen);
        assert_eq!(renderer.tracks[0].audio.len(), 1);
        assert!(
            renderer.tracks[0]
                .events
                .iter()
                .all(|ev| ev.beat >= 2.0 - 1e-9),
            "Frozen clip1 MIDI notes must not retrigger live"
        );
        renderer.play();
        let mut out0 = vec![[0.0; 2]; 2_000];
        renderer.render(&[], &mut out0).unwrap();
        assert!(has_native_audio(&out0), "Frozen region cache at 0..1 must play");

        // Now freeze clip2 at start_beat = 2.0 too -> offline seek must start audio right at WAV start.
        let sliced2 = project
            .slice_project_for_region(
                track_id,
                crate::model::RegionCacheKind::Clip,
                clip2_id,
                2.0,
                3.0,
            )
            .unwrap();
        let wav2_rel = format!("cache/{clip2_id}.wav");
        let wav2_path = dir.path().join(&wav2_rel);
        let render_end2 = render_region_cache_with_cancel(
            &sliced2,
            dir.path(),
            &wav2_path,
            2.0,
            3.0,
            8_000,
            &cancelled,
        )
        .unwrap();
        assert!(render_end2 >= 3.0);
        let wave2 = load_wave(&wav2_path).unwrap();
        assert!(
            has_native_audio(&wave2.samples[..2_000]),
            "Region cache starting at beat 2.0 must place beat 2.0 audio at frame 0 of WAV"
        );
        let sig2 = project.region_render_signature(
            project.find_track(track_id).unwrap(),
            crate::model::RegionCacheKind::Clip,
            clip2_id,
            2.0,
            3.0,
        );
        project.tracks[0]
            .region_caches
            .push(crate::model::RegionRenderCache {
                id: Uuid::new_v4(),
                kind: crate::model::RegionCacheKind::Clip,
                region_id: clip2_id,
                path: wav2_rel,
                signature: sig2,
                start_beat: 2.0,
                end_beat: 3.0,
                render_end_beat: render_end2,
                storage: crate::cache::CacheStorage::Persistent,
            });
        // When every clip is covered by valid region caches, Renderer marks the track frozen,
        // skips instantiating the live instrument (saving RAM/CPU), and schedules zero MIDI events.
        let mut fully_frozen = Renderer::new(project, dir.path(), 8_000).unwrap();
        assert!(fully_frozen.tracks[0].frozen);
        assert!(fully_frozen.tracks[0].synth.is_none());
        assert!(fully_frozen.tracks[0].events.is_empty());
        fully_frozen.seek(2.0);
        fully_frozen.play();
        let mut out2 = vec![[0.0; 2]; 2_000];
        fully_frozen.render(&[], &mut out2).unwrap();
        assert!(has_native_audio(&out2));
    }

    #[test]
    fn render_worker_loopback_test_measures_delay_and_emits_event() {
        let rate = 16_000_u32;
        let origin = std::time::Instant::now();
        let shared = Arc::new(Shared { loopback_clock_origin: Some(origin), ..Default::default() });
        shared.running.store(true, Ordering::Relaxed);
        shared.output_latency_ns.store(4_000_000, Ordering::Relaxed);
        shared
            .output_target_frames
            .store(BLOCK as u32, Ordering::Relaxed);
        let (commands, receiver) = unbounded();
        let (events, event_receiver) = unbounded();
        let (mut producer, mut consumer) = RingBuffer::new(BLOCK * 32);
        let (mut input_producer, input) = RingBuffer::new(rate as usize * 2);
        let worker_shared = shared.clone();
        let worker = thread::spawn(move || {
            render_worker(receiver, events, worker_shared, &mut producer, input, rate);
        });

        let request = Uuid::new_v4();
        commands.send(Command::StartLoopbackTest(request)).unwrap();

        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        let mut consumed = 0_u64;
        let mut measured = None;
        while std::time::Instant::now() < deadline && measured.is_none() {
            while let Ok(frame) = consumer.pop() {
                let at = origin + Duration::from_secs_f64(consumed as f64 / f64::from(rate))
                    + Duration::from_millis(18);
                input_producer.push(CapturedFrame { source_key: 0, samples: frame, at }).unwrap_or_else(|_| panic!("capture capacity"));
                consumed += 1;
            }
            while let Ok(event) = event_receiver.try_recv() {
                if let EngineEvent::LoopbackMeasured(id, res) = event {
                    assert_eq!(id, request);
                    measured = Some(res);
                }
            }
            thread::sleep(Duration::from_millis(2));
        }

        shared.running.store(false, Ordering::Relaxed);
        assert!(finish_worker(worker, Duration::from_secs(2)));

        let result = measured
            .expect("Expected LoopbackMeasured event before timeout")
            .expect("Loopback probe measurement should succeed");
        assert!(
            (result.total_round_trip_ms - 18.0).abs() < 0.1,
            "expected ~18 ms RT, got {:.2} ms",
            result.total_round_trip_ms
        );
        assert!(
            (result.recommended_offset_ms - 14.0).abs() < 0.1,
            "expected ~+14 ms offset, got {:.2} ms",
            result.recommended_offset_ms
        );
        assert!(result.peak_correlation > 0.7);
        assert!(result.snr_db > 12.0);
    }
}
