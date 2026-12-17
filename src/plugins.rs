//! VST3 discovery and instrument hosting. Native controllers and editors have
//! one shared UI owner thread; the render worker drives only the processor path.
//!
//! Discovery isolates native factory code in a short-lived copy of this executable.
//! DSP runs on the render worker or in optional per-instance processes, never in the device callback.

use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use vst3_host::{
    AudioBusBuffer, BusAudioBuffers, MidiChannel, Plugin, PluginEvent, PluginEventData,
};

pub mod isolation;
#[path = "../plugins/noctave-orchestra/src/contract.rs"]
pub mod orchestra;
mod control;
mod effect;
mod relocate;
pub use effect::PluginEffect;
pub(crate) use relocate::relink_for_export;
pub use relocate::relink_project;

const PROBE_PREFIX: &str = "NOCTAVE_VST3_METADATA=";
const PROBE_ERROR_PREFIX: &str = "NOCTAVE_VST3_ERROR=";
const PROBE_TIMEOUT: Duration = Duration::from_secs(10);
const MT_OUTPUT_CLASS_ID: &str = "E79A02246D7767B26A4FFB0690BFCFC8";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PluginDescriptor {
    pub path: PathBuf,
    pub class_id: String,
    pub name: String,
    pub vendor: String,
    pub category: String,
}

impl PluginDescriptor {
    pub fn is_instrument(&self) -> bool {
        self.category.to_ascii_lowercase().contains("instrument")
    }

    pub fn is_effect(&self) -> bool {
        !self.is_instrument()
            && self
                .category
                .split('|')
                .any(|category| category.eq_ignore_ascii_case("Fx"))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginScanIssue {
    pub path: PathBuf,
    pub message: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PluginScanReport {
    pub plugins: Vec<PluginDescriptor>,
    pub issues: Vec<PluginScanIssue>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginParameter {
    pub id: u32,
    pub name: String,
    pub unit: String,
    pub value: f64,
    pub min: f64,
    pub max: f64,
    pub default: f64,
    pub step_count: i32,
    pub read_only: bool,
    pub can_automate: bool,
    pub display: String,
}

pub type ParameterInfo = PluginParameter;

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct PluginNoteEvent {
    pub note: u8,
    /// Normalized MIDI velocity, 0.0..=1.0.
    pub velocity: f32,
    pub on: bool,
    pub offset: usize,
}

pub fn default_search_paths() -> Vec<PathBuf> {
    let mut paths = vst3_host::discovery::scan_standard_paths();
    #[cfg(target_os = "windows")]
    {
        if let Some(common) = std::env::var_os("CommonProgramFiles") {
            paths.push(PathBuf::from(common).join("VST3"));
        }
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            paths.push(PathBuf::from(local).join("Programs/Common/VST3"));
        }
        paths.extend(BUNDLED_INSTRUMENTS.iter().filter_map(|&(name, bank)| bundled_path(name, bank)));
    }
    paths.sort();
    paths.dedup();
    paths
}

const BUNDLED_INSTRUMENTS: &[(&str, Option<&str>)] = &[
    ("Noctave Prism", None),
    ("Noctave Piano", Some("Concert Grand.pcm")),
    ("Noctave Guitar", Some("Electric Guitar.pcm")),
    ("Noctave Bass", Some("Electric Bass.pcm")),
    ("Noctave Ambient Keys", Some("Ambient Keys.pcm")),
    (orchestra::NAME, None),
    ("Noctave Atmos", Some("Atmos.pcm")),
    ("Noctave Breaks", Some("Breaks.pcm")),
    ("Noctave Pulse", Some("Pulse.pcm")),
];

pub fn is_bundled_instrument(name: &str) -> bool {
    BUNDLED_INSTRUMENTS.iter().any(|&(bundled, _)| bundled == name)
}

fn bundled_path(name: &str, bank: Option<&str>) -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let file = format!("{name}.vst3");
    let bundle = exe.parent()?.join("Plugins").join(&file);
    (bundle.join("Contents/x86_64-win").join(file).is_file()
        && (name != orchestra::NAME
            || orchestra::RESOURCES.iter().all(|resource| bundle.join("Contents/Resources").join(resource).is_file()))
        && bank.is_none_or(|file| bundle.join("Contents/Resources").join(file).is_file()))
        .then_some(bundle)
}

pub fn bundled_instruments() -> impl Iterator<Item = PluginDescriptor> {
    BUNDLED_INSTRUMENTS.iter().filter_map(|&(name, bank)| bundled_instrument(name, bank))
}

pub fn prioritize_bundled_instruments(plugins: &mut Vec<PluginDescriptor>) {
    plugins.retain(|plugin| !relocate::is_retired(&plugin.class_id));
    for bundled in bundled_instruments() {
        plugins.retain(|candidate| !candidate.class_id.eq_ignore_ascii_case(&bundled.class_id));
        plugins.push(bundled);
    }
}

fn bundled_instrument(name: &str, bank: Option<&str>) -> Option<PluginDescriptor> {
    let bundle = bundled_path(name, bank)?;
    // Discover bundled instruments from static metadata without opening their banks.
    let metadata = vst3_host::discovery::read_module_info(&bundle).ok()??;
    metadata.classes.into_iter().find_map(|class| {
        (class.category == "Audio Module Class" && class.name == name).then(|| {
            PluginDescriptor {
                path: bundle.clone(),
                class_id: class.class_id,
                name: class.name,
                vendor: metadata.factory.vendor.clone(),
                category: class.sub_categories.join("|"),
            }
        })
    })
}

pub fn scan_plugins(paths: &[PathBuf]) -> Vec<PluginDescriptor> {
    scan_plugins_with_report(paths).plugins
}

/// File traversal and static JSON parsing do not execute plugin code. Legacy
/// modules are introspected by a disposable child with a bounded timeout.
pub fn scan_plugins_with_report(paths: &[PathBuf]) -> PluginScanReport {
    let mut report = PluginScanReport::default();
    let mut candidates = Vec::new();
    let mut visited = HashSet::new();
    for path in paths {
        collect_candidates(path, &mut candidates, &mut visited, &mut report.issues, 0);
    }
    candidates.sort();
    candidates.dedup();
    for path in candidates {
        let result = match vst3_host::discovery::read_module_info(&path) {
            Ok(Some(metadata)) => {
                let descriptors = metadata
                    .classes
                    .into_iter()
                    .filter(|class| class.category == "Audio Module Class")
                    .map(|class| PluginDescriptor {
                        path: path.clone(),
                        class_id: class.class_id,
                        name: class.name,
                        vendor: if class.vendor.is_empty() {
                            metadata.factory.vendor.clone()
                        } else {
                            class.vendor
                        },
                        category: class.sub_categories.join("|"),
                    })
                    .collect::<Vec<_>>();
                if descriptors.is_empty() {
                    Err("No audio processor class in module metadata".to_string())
                } else {
                    Ok(descriptors)
                }
            }
            Ok(None) => probe_isolated(&path),
            Err(error) => Err(format!("Invalid module metadata: {error}")),
        };
        match result {
            Ok(descriptors) => report.plugins.extend(descriptors),
            Err(message) => report.issues.push(PluginScanIssue { path, message }),
        }
    }
    report.plugins.retain(|plugin| !relocate::is_retired(&plugin.class_id));
    report.plugins.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.path.cmp(&b.path))
            .then_with(|| a.class_id.cmp(&b.class_id))
    });
    report
        .plugins
        .dedup_by(|a, b| a.path == b.path && a.class_id == b.class_id);
    report
}

fn collect_candidates(
    path: &Path,
    candidates: &mut Vec<PathBuf>,
    visited: &mut HashSet<PathBuf>,
    issues: &mut Vec<PluginScanIssue>,
    depth: usize,
) {
    if !path.exists() {
        return;
    }
    let Ok(canonical) = path.canonicalize() else {
        return;
    };
    if !visited.insert(canonical) {
        return;
    }
    if path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("vst3"))
    {
        candidates.push(path.to_path_buf());
        return;
    }
    if !path.is_dir() {
        return;
    }
    if depth >= 64 {
        issues.push(PluginScanIssue {
            path: path.to_path_buf(),
            message: "Plugin folder nesting exceeds 64 levels".to_string(),
        });
        return;
    }
    match std::fs::read_dir(path) {
        Ok(entries) => {
            for entry in entries.flatten() {
                collect_candidates(&entry.path(), candidates, visited, issues, depth + 1);
            }
        }
        Err(error) => issues.push(PluginScanIssue {
            path: path.to_path_buf(),
            message: error.to_string(),
        }),
    }
}

fn probe_isolated(path: &Path) -> Result<Vec<PluginDescriptor>, String> {
    let executable = std::env::current_exe().map_err(|error| error.to_string())?;
    let mut command = Command::new(executable);
    command
        .arg("--vst3-probe")
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = command
        .spawn()
        .map_err(|error| format!("Could not start plugin probe: {error}"))?;
    let mut stdout = child
        .stdout
        .take()
        .ok_or("Plugin probe has no output stream")?;
    // Drain output concurrently so native diagnostics can never fill the OS pipe
    // and stall the child. Retain a bounded tail containing our final JSON record.
    let (output_sender, output_receiver) = std::sync::mpsc::sync_channel(1);
    std::thread::spawn(move || {
        const MAX_OUTPUT: usize = 4 * 1024 * 1024;
        let mut output = Vec::new();
        let mut chunk = [0_u8; 4096];
        loop {
            match stdout.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(length) => {
                    if output.len() + length > MAX_OUTPUT {
                        let discard = (output.len() + length - MAX_OUTPUT).min(output.len());
                        output.drain(..discard);
                    }
                    output.extend_from_slice(&chunk[..length]);
                }
            }
        }
        let _ = output_sender.send(output);
    });
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() < PROBE_TIMEOUT => {
                std::thread::sleep(Duration::from_millis(20))
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Plugin metadata probe timed out after 10 seconds".to_string());
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("Plugin probe failed: {error}"));
            }
        }
    };
    let output = output_receiver
        .recv_timeout(Duration::from_millis(500))
        .map_err(|_| "Plugin probe output stream did not close".to_string())?;
    let output = String::from_utf8_lossy(&output);
    if !status.success() {
        let reason = output
            .lines()
            .rev()
            .find_map(|line| line.strip_prefix(PROBE_ERROR_PREFIX))
            .and_then(|record| serde_json::from_str::<String>(record).ok());
        return Err(reason
            .unwrap_or_else(|| format!("Plugin metadata probe exited unsuccessfully ({status})")));
    }
    let record = output
        .lines()
        .rev()
        .find_map(|line| line.strip_prefix(PROBE_PREFIX))
        .ok_or("Plugin probe did not return metadata; check the --vst3-probe CLI handler")?;
    serde_json::from_str(record).map_err(|error| format!("Invalid plugin probe response: {error}"))
}

/// Main must dispatch `--vst3-probe PATH` here before constructing the GUI or engine.
/// This function executes native factory code and must run only in the probe child.
pub fn probe_cli(path: &Path) -> Result<(), String> {
    let descriptors = match probe_descriptors(path) {
        Ok(descriptors) => descriptors,
        Err(error) => {
            if let Ok(json) = serde_json::to_string(&error) {
                println!("{PROBE_ERROR_PREFIX}{json}");
            }
            return Err(error);
        }
    };
    let json = serde_json::to_string(&descriptors).map_err(|error| error.to_string())?;
    println!("{PROBE_PREFIX}{json}");
    Ok(())
}

pub fn probe_descriptors(path: &Path) -> Result<Vec<PluginDescriptor>, String> {
    control::probe_on_owner(path.to_path_buf())
}

fn read_native_descriptors(path: &Path) -> Result<Vec<PluginDescriptor>, String> {
    let detailed = vst3_host::get_detailed_plugin_info(path).map_err(|error| error.to_string())?;
    let descriptors = detailed
        .classes
        .iter()
        .filter(|class| class.category == "Audio Module Class")
        .map(|class| PluginDescriptor {
            path: path.to_path_buf(),
            class_id: class.class_id.clone(),
            name: class.name.clone(),
            vendor: detailed.info.vendor.clone(),
            category: if class.class_id == detailed.info.uid {
                detailed.info.category.clone()
            } else {
                "Audio Module Class".to_string()
            },
        })
        .collect::<Vec<_>>();
    if descriptors.is_empty() {
        Err("No VST3 audio processor classes were found".to_string())
    } else {
        Ok(descriptors)
    }
}

pub struct PluginInstrument {
    instance_id: uuid::Uuid,
    plugin: Option<std::sync::Arc<std::sync::Mutex<Plugin>>>,
    control: control::ControlOwner,
    buffers: BusAudioBuffers,
    descriptor: PluginDescriptor,
    max_block_size: usize,
    processed_frames: usize,
    active_notes: [u16; 128],
    // Identified sequencer and live notes must not release one another when
    // they happen to have the same MIDI pitch.
    active_voices: std::collections::HashMap<i32, u8>,
    host_release: crate::instrument_controls::HostReleaseSettings,
    note_off_delay: crate::instrument_controls::NoteOffDelay,
    host_events: Vec<(PluginNoteEvent, i32)>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct InstrumentOutputPort {
    pub index: usize,
    pub name: String,
    pub channels: usize,
}

/// Copy a completed output without flattening buses, allocating, or advancing DSP.
fn copy_audio_output_bus(
    outputs: &[AudioBusBuffer],
    index: usize,
    processed_frames: usize,
    left: &mut [f32],
    right: &mut [f32],
) -> Result<(), String> {
    left.fill(0.0);
    right.fill(0.0);
    if left.len() != right.len() || left.is_empty() || left.len() != processed_frames {
        return Err("VST3 output copy must match the last completed process block".into());
    }
    let bus = outputs.get(index).ok_or("VST3 output bus is unavailable")?;
    if !bus.active {
        return Ok(());
    }
    let source_left = bus
        .channels
        .first()
        .ok_or("VST3 output bus has no channels")?;
    let source_right = &bus.channels[usize::from(bus.channels.len() > 1)];
    if source_left.len() < processed_frames || source_right.len() < processed_frames {
        return Err("VST3 output bus is shorter than the completed process block".into());
    }
    for ((left, right), (source_left, source_right)) in left
        .iter_mut()
        .zip(right.iter_mut())
        .zip(source_left.iter().zip(source_right.iter()))
    {
        *left = if source_left.is_finite() {
            *source_left
        } else {
            0.0
        };
        *right = if source_right.is_finite() {
            *source_right
        } else {
            0.0
        };
    }
    Ok(())
}

fn event_ppq_position(
    sample_position: i64,
    offset: usize,
    sample_rate: f64,
    bpm: f64,
    beat: Option<f64>,
) -> f64 {
    let start = beat.unwrap_or_else(|| sample_position as f64 / sample_rate * bpm / 60.0);
    start + offset as f64 / sample_rate * bpm / 60.0
}

impl PluginInstrument {
    pub fn load(
        descriptor: &PluginDescriptor,
        sample_rate: f64,
        block_size: usize,
    ) -> Result<Self, String> {
        if !sample_rate.is_finite()
            || sample_rate <= 0.0
            || block_size == 0
            || block_size > i32::MAX as usize
        {
            return Err("Invalid VST3 sample rate or block size".to_string());
        }
        let (control, plugin, buffers, descriptor) =
            control::ControlOwner::spawn(descriptor, sample_rate, block_size)?;
        Ok(Self {
            instance_id: uuid::Uuid::new_v4(),
            plugin: Some(plugin),
            control,
            buffers,
            descriptor,
            max_block_size: block_size,
            processed_frames: 0,
            active_notes: [0; 128],
            active_voices: Default::default(),
            host_release: Default::default(),
            note_off_delay: Default::default(),
            host_events: Vec::with_capacity(256),
        })
    }

    pub fn descriptor(&self) -> &PluginDescriptor {
        &self.descriptor
    }

    /// Hold note-offs in the host, independently of vendor release parameters.
    /// Bypassing releases pending tails, not still-held keys. Active duration edits
    /// retime existing tails from their original note-off timestamps.
    pub fn configure_host_release(
        &mut self,
        settings: crate::instrument_controls::HostReleaseSettings,
    ) -> Result<(), String> {
        settings.validate()?;
        if settings == self.host_release {
            return Ok(());
        }
        if settings.is_bypassed() {
            self.host_events.clear();
            self.note_off_delay.drain_pending(&mut self.host_events);
            for index in 0..self.host_events.len() {
                let (event, id) = self.host_events[index];
                self.queue_identified_note(event, id, 0, 120.0)?;
            }
            self.host_events.clear();
        }
        self.host_release = settings;
        Ok(())
    }

    pub(crate) fn instance_id(&self) -> uuid::Uuid {
        self.instance_id
    }

    /// Stable VST3 bus slots, including any inactive auxiliary outputs.
    pub(crate) fn output_bus_count(&self) -> usize {
        self.buffers.outputs.len()
    }

    pub(crate) fn output_ports(&self) -> Vec<InstrumentOutputPort> {
        let layout = self.plugin.as_ref().and_then(|plugin| plugin.try_lock().ok())
            .and_then(|plugin| plugin.bus_info().ok());
        self.buffers.outputs.iter().enumerate()
            .take(crate::routing::MAX_INSTRUMENT_OUTPUTS).skip(1)
            .filter(|(_, bus)| bus.active && (1..=2).contains(&bus.channels.len()))
            .filter_map(|(index, bus)| {
                let info = layout.as_ref().and_then(|layout| layout.audio_outputs.get(index));
                if info.is_some_and(|info| info.flags & 2 != 0) {
                    return None;
                }
                let name = info.map(|info| info.name.trim()).filter(|name| !name.is_empty())
                    .map_or_else(|| format!("Output {}", index + 1), str::to_owned);
                Some(InstrumentOutputPort { index, name, channels: bus.channels.len() })
            }).collect()
    }

    /// Read one output produced by the last process call; no additional DSP runs.
    pub(crate) fn copy_output_bus(
        &self,
        bus: usize,
        left: &mut [f32],
        right: &mut [f32],
    ) -> Result<(), String> {
        copy_audio_output_bus(
            &self.buffers.outputs,
            bus,
            self.processed_frames,
            left,
            right,
        )
    }

    fn lock_plugin(&self) -> std::sync::MutexGuard<'_, Plugin> {
        self.plugin
            .as_ref()
            .expect("Live VST instrument")
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
    }

    pub fn has_native_editor(&self) -> bool {
        self.control.has_editor()
    }

    /// Native controller/window calls return to their initialization thread.
    /// Message dispatch is independent of the DSP render worker.
    pub fn open_editor(&mut self) -> Result<(), String> {
        self.control.open_editor(false)
    }

    #[cfg(all(test, windows))]
    pub(crate) fn open_hidden_editor(&self) -> Result<(), String> {
        self.control.open_editor(true)
    }

    pub fn close_editor(&mut self) {
        let _ = self.control.close_editor();
    }

    pub(crate) fn request_editor(&self, should_open: bool) -> Result<(), String> {
        self.control.request_editor(should_open)
    }

    /// Poll nonblocking controller feedback. Native messages are dispatched by
    /// the controller owner, including while transport is paused.
    pub fn service_editor(&mut self) -> Result<(), String> {
        if let Some(buffers) = self.control.poll()? {
            self.buffers = buffers;
            self.processed_frames = 0;
        }
        Ok(())
    }

    pub fn editor_is_open(&self) -> bool {
        self.control.editor_is_open()
    }

    /// Writes the main active output bus (mono is duplicated to stereo). Auxiliary
    /// output buses remain available through `copy_output_bus` after this call.
    pub fn process(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        events: &[PluginNoteEvent],
        bpm: f64,
        sample_position: i64,
        playing: bool,
    ) -> Result<(), String> {
        self.process_events(
            left,
            right,
            events.iter().map(|event| (*event, -1)),
            bpm,
            sample_position,
            None,
            playing,
        )
    }

    /// Constant-tempo compatibility path for hosts using identified note IDs.
    pub fn process_identified(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        events: &[(PluginNoteEvent, i32)],
        bpm: f64,
        sample_position: i64,
        playing: bool,
    ) -> Result<(), String> {
        self.process_events(
            left,
            right,
            events.iter().copied(),
            bpm,
            sample_position,
            None,
            playing,
        )
    }

    /// Tempo automation supplies its integrated musical beat independently of
    /// the elapsed sample clock, so synced DSP does not jump when BPM changes.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn process_identified_at_beat(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        events: &[(PluginNoteEvent, i32)],
        bpm: f64,
        sample_position: i64,
        beat: f64,
        playing: bool,
    ) -> Result<(), String> {
        self.process_events(
            left,
            right,
            events.iter().copied(),
            bpm,
            sample_position,
            Some(beat),
            playing,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn process_events<I>(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        events: I,
        bpm: f64,
        sample_position: i64,
        beat: Option<f64>,
        playing: bool,
    ) -> Result<(), String>
    where
        I: Iterator<Item = (PluginNoteEvent, i32)> + Clone,
    {
        self.processed_frames = 0;
        left.fill(0.0);
        right.fill(0.0);
        let frames = left.len();
        if frames != right.len() || frames == 0 || frames > self.max_block_size {
            return Err("VST3 process buffers must have equal, nonzero lengths within configured block size".to_string());
        }
        if !bpm.is_finite() || bpm <= 0.0 {
            return Err("VST3 tempo must be finite and positive".to_string());
        }
        if beat.is_some_and(|beat| !beat.is_finite()) {
            return Err("VST3 musical position must be finite".to_string());
        }
        for (event, note_id) in events.clone() {
            if event.note > 127
                || !event.velocity.is_finite()
                || !(0.0..=1.0).contains(&event.velocity)
                || event.offset >= frames
                || note_id < -1
            {
                return Err("Invalid VST3 note, velocity or sample offset".to_string());
            }
        }
        self.lock_plugin()
            .set_tempo(bpm)
            .map_err(|error| error.to_string())?;
        self.lock_plugin()
            .set_playing(playing)
            .map_err(|error| error.to_string())?;
        self.lock_plugin()
            .set_sample_position(sample_position)
            .map_err(|error| error.to_string())?;
        if let Some(beat) = beat {
            self.lock_plugin()
                .set_musical_position(beat)
                .map_err(|error| error.to_string())?;
        }
        if self.host_release.is_bypassed() {
            for (event, note_id) in events {
                self.queue_identified_note_at_beat(event, note_id, sample_position, bpm, beat)?;
            }
        } else {
            self.note_off_delay.schedule(
                events, frames, self.buffers.sample_rate, &self.host_release, &mut self.host_events,
            )?;
            for index in 0..self.host_events.len() {
                let (event, note_id) = self.host_events[index];
                self.queue_identified_note_at_beat(event, note_id, sample_position, bpm, beat)?;
            }
        }
        for bus in self
            .buffers
            .inputs
            .iter_mut()
            .chain(&mut self.buffers.outputs)
        {
            for channel in &mut bus.channels {
                // Capacity is retained at max_block_size, so variable final blocks
                // reuse the allocation made when the instrument was loaded.
                channel.resize(frames, 0.0);
                channel.fill(0.0);
            }
        }
        self.buffers.block_size = frames;
        self.plugin
            .as_ref()
            .expect("Live VST instrument")
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .process_bus_audio(&mut self.buffers)
            .map_err(|error| error.to_string())?;
        let main_bus = self
            .buffers
            .outputs
            .iter()
            .position(|bus| bus.active && !bus.channels.is_empty())
            .ok_or("VST3 main output bus became unavailable")?;
        copy_audio_output_bus(&self.buffers.outputs, main_bus, frames, left, right)?;
        self.processed_frames = frames;
        Ok(())
    }

    fn queue_note(
        &mut self,
        event: PluginNoteEvent,
        sample_position: i64,
        bpm: f64,
    ) -> Result<(), String> {
        self.queue_identified_note(event, -1, sample_position, bpm)
    }

    fn queue_identified_note(
        &mut self,
        event: PluginNoteEvent,
        note_id: i32,
        sample_position: i64,
        bpm: f64,
    ) -> Result<(), String> {
        self.queue_identified_note_at_beat(event, note_id, sample_position, bpm, None)
    }

    fn queue_identified_note_at_beat(
        &mut self,
        event: PluginNoteEvent,
        note_id: i32,
        sample_position: i64,
        bpm: f64,
        beat: Option<f64>,
    ) -> Result<(), String> {
        let index = event.note as usize;
        let on = event.on && event.velocity > 0.0;
        if note_id >= 0 {
            if on {
                if let Some(previous_pitch) = self.active_voices.get(&note_id).copied() {
                    self.queue_identified_note_at_beat(
                        PluginNoteEvent {
                            note: previous_pitch,
                            velocity: 0.0,
                            on: false,
                            offset: event.offset,
                        },
                        note_id,
                        sample_position,
                        bpm,
                        beat,
                    )?;
                }
            } else if self.active_voices.get(&note_id) != Some(&event.note) {
                // Duplicate/stale releases must not affect a newer voice of
                // the same pitch that belongs to another source.
                return Ok(());
            }
        }
        let data = if on {
            PluginEventData::NoteOn {
                channel: 0,
                pitch: event.note as i16,
                tuning: 0.0,
                velocity: event.velocity,
                length: 0,
                note_id,
            }
        } else {
            PluginEventData::NoteOff {
                channel: 0,
                pitch: event.note as i16,
                tuning: 0.0,
                velocity: event.velocity,
                note_id,
            }
        };
        let ppq_position = event_ppq_position(
            sample_position,
            event.offset,
            self.buffers.sample_rate,
            bpm,
            beat,
        );
        self.lock_plugin()
            .send_plugin_event(PluginEvent {
                bus_index: 0,
                sample_offset: event.offset as i32,
                ppq_position,
                flags: 0,
                data,
            })
            .map_err(|error| error.to_string())?;
        if note_id >= 0 {
            if on {
                self.active_voices.insert(note_id, event.note);
            } else {
                self.active_voices.remove(&note_id);
            }
        } else {
            self.active_notes[index] = if on {
                self.active_notes[index].saturating_add(1)
            } else {
                self.active_notes[index].saturating_sub(1)
            };
        }
        Ok(())
    }

    /// Clip edits release only voices whose note geometry changed. Other
    /// timeline notes and live input keep their envelopes and original gain.
    pub(crate) fn release_voices(&mut self, ids: &HashSet<i32>) -> Result<(), String> {
        self.note_off_delay.cancel_voices(ids);
        for &id in ids {
            let Some(pitch) = self.active_voices.get(&id).copied() else {
                continue;
            };
            self.queue_identified_note(
                PluginNoteEvent {
                    note: pitch,
                    velocity: 0.0,
                    on: false,
                    offset: 0,
                },
                id,
                0,
                120.0,
            )?;
        }
        Ok(())
    }

    pub fn panic(&mut self) -> Result<(), String> {
        self.note_off_delay.clear();
        self.host_events.clear();
        let voices: Vec<_> = self
            .active_voices
            .iter()
            .map(|(&id, &pitch)| (id, pitch))
            .collect();
        for (id, pitch) in voices {
            self.queue_identified_note(
                PluginNoteEvent {
                    note: pitch,
                    velocity: 0.0,
                    on: false,
                    offset: 0,
                },
                id,
                0,
                120.0,
            )?;
        }
        for note in 0..128 {
            let count = self.active_notes[note];
            for _ in 0..count {
                self.queue_note(
                    PluginNoteEvent {
                        note: note as u8,
                        velocity: 0.0,
                        on: false,
                        offset: 0,
                    },
                    0,
                    120.0,
                )?;
            }
        }
        self.lock_plugin()
            .send_midi_cc(64, 0, MidiChannel::Ch1)
            .map_err(|error| error.to_string())?;
        // Note-off plus pedal-up releases exactly the voices we own. Generic
        // reset-controller/all-sounds-off mappings can alter a preset's gain
        // or envelope and are unnecessary on every stop and project edit.
        Ok(())
    }

    pub fn parameters(&self) -> Result<Vec<PluginParameter>, String> {
        self.control.parameters()
    }

    /// Queue a controller query without waiting on its native message loop.
    pub(crate) fn request_parameters(
        &self,
    ) -> Result<crossbeam_channel::Receiver<Result<Vec<PluginParameter>, String>>, String> {
        self.control.request_parameters()
    }

    pub fn set_parameter(&mut self, id: u32, value: f64) -> Result<(), String> {
        if !value.is_finite() || !(0.0..=1.0).contains(&value) {
            return Err("VST3 parameter values must be normalized to 0.0..=1.0".to_string());
        }
        self.lock_plugin()
            .set_parameter(id, value)
            .map_err(|error| error.to_string())
    }

    pub fn control_change(&mut self, controller: u8, value: u8) -> Result<(), String> {
        self.lock_plugin()
            .send_midi_cc(controller, value, MidiChannel::Ch1)
            .map_err(|error| error.to_string())
    }

    /// 14-bit MIDI pitch bend; center is 8192, valid range is 0..=16383.
    pub fn pitch_bend(&mut self, value: u16) -> Result<(), String> {
        self.lock_plugin()
            .send_midi_event(vst3_host::MidiEvent::PitchBend {
                channel: MidiChannel::Ch1,
                value,
            })
            .map_err(|error| error.to_string())
    }

    pub(crate) fn queue_midi_controls(
        &self,
        controls: &[(usize, crate::midi_expression::MidiControl)],
    ) -> Result<(), String> {
        use crate::midi_expression::MidiControl;
        if controls.is_empty() {
            return Ok(());
        }
        let mut plugin = self.lock_plugin();
        for &(offset, control) in controls {
            let event = match control {
                MidiControl::PitchBend(value) => vst3_host::MidiEvent::PitchBend {
                    channel: MidiChannel::Ch1, value,
                },
                MidiControl::Modulation(value) => vst3_host::MidiEvent::ControlChange {
                    channel: MidiChannel::Ch1, controller: 1, value,
                },
                MidiControl::Sustain(value) => vst3_host::MidiEvent::ControlChange {
                    channel: MidiChannel::Ch1, controller: 64, value,
                },
            };
            plugin.send_midi_event_at(event, offset as i32).map_err(|error| error.to_string())?;
        }
        Ok(())
    }

    pub fn save_state(&self) -> Result<Vec<u8>, String> {
        self.control.save_state()
    }

    /// Deliver queued processor parameters without consuming any audio frames.
    /// State capture must work even while the device stops draining its queue.
    pub(crate) fn flush_pending_parameters(&mut self) -> Result<(), String> {
        self.processed_frames = 0;
        let frames = self.buffers.block_size;
        for bus in self
            .buffers
            .inputs
            .iter_mut()
            .chain(&mut self.buffers.outputs)
        {
            for channel in &mut bus.channels {
                channel.clear();
            }
        }
        self.buffers.block_size = 0;
        // The VST3 host hides all audio buses for a zero-sample process call.
        // Its parameter queues are delivered, but the process clock advances 0.
        let result = self
            .plugin
            .as_ref()
            .expect("Live VST instrument")
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .process_bus_audio(&mut self.buffers)
            .map_err(|error| error.to_string());
        self.buffers.block_size = frames;
        for bus in self
            .buffers
            .inputs
            .iter_mut()
            .chain(&mut self.buffers.outputs)
        {
            for channel in &mut bus.channels {
                channel.resize(frames, 0.0);
            }
        }
        result
    }

    /// State snapshots finish asynchronously while rendering continues.
    pub(crate) fn request_state(
        &self,
    ) -> Result<crossbeam_channel::Receiver<Result<Vec<u8>, String>>, String> {
        self.control.request_state()
    }

    pub fn load_state(&mut self, state: &[u8]) -> Result<(), String> {
        self.processed_frames = 0;
        self.panic()?;
        self.buffers = self.control.load_state(state, self.max_block_size)?;
        Ok(())
    }

    /// Prepare this disposable instance for faster-than-real-time rendering.
    /// The native owner thread switches VST3 processing to Offline and rebuilds
    /// its buffers; sample libraries can then stream synchronously from the
    /// first note. This does not open an editor, wait, or change saved presets.
    /// Live instruments remain in their default real-time mode unless called.
    pub fn prepare_offline_render(&mut self) -> Result<(), String> {
        self.processed_frames = 0;
        self.panic()?;
        self.buffers = self.control.prepare_offline_render(self.max_block_size)?;
        Ok(())
    }

    pub fn latency_samples(&self) -> u32 {
        self.control.latency_samples()
    }

    pub fn tail_samples(&self) -> u32 {
        self.control.tail_samples()
    }

    pub fn set_time_signature(&mut self, numerator: i32, denominator: i32) -> Result<(), String> {
        self.lock_plugin()
            .set_time_signature(numerator, denominator)
            .map_err(|error| error.to_string())
    }
}

impl Drop for PluginInstrument {
    fn drop(&mut self) {
        // The controller owner closes its window and performs native teardown.
        // Relinquish the DSP-side reference before requesting that final drop.
        drop(self.plugin.take());
        self.control.shutdown();
    }
}

#[derive(Debug, Serialize)]
pub struct PluginSmokeReport {
    pub name: String,
    pub frames: usize,
    pub peak: f32,
    pub parameters: usize,
    pub state_bytes: usize,
    pub state_roundtrip_ok: bool,
}

/// Validate native attach/message-pump/detach without displaying a plugin window.
#[cfg(target_os = "windows")]
pub fn smoke_test_editor(path: &Path) -> Result<(), String> {
    let descriptor = probe_descriptors(path)?
        .into_iter()
        .next()
        .ok_or("No plugin class")?;
    let mut instrument = PluginInstrument::load(&descriptor, 48_000.0, 256)?;
    instrument.control.open_editor(true)?;
    if !instrument.editor_is_open() {
        return Err("Plugin editor did not attach to the hidden host window".to_string());
    }
    for _ in 0..20 {
        instrument.service_editor()?;
        std::thread::sleep(Duration::from_millis(10));
    }
    instrument.close_editor();
    if instrument.editor_is_open() {
        return Err("Plugin editor did not close".to_string());
    }
    // Reattach once to verify the controller survives the first view's removal.
    instrument.control.open_editor(true)?;
    instrument.service_editor()?;
    instrument.close_editor();
    Ok(())
}

/// Exercise native DSP and state offline. No audio device or editor is opened.
pub fn smoke_test(path: &Path) -> Result<PluginSmokeReport, String> {
    let descriptor = probe_descriptors(path)?
        .into_iter()
        .next()
        .ok_or("No plugin class")?;
    let mut instrument = PluginInstrument::load(&descriptor, 48_000.0, 256)?;
    let original = instrument.parameters()?;
    let state = instrument.save_state()?;
    let mut left = [0.0_f32; 256];
    let mut right = [0.0_f32; 256];
    let mut peak = 0.0_f32;
    for block in 0..188 {
        let events = if block == 0 {
            vec![PluginNoteEvent {
                note: 60,
                velocity: 0.8,
                on: true,
                offset: 7,
            }]
        } else if block == 140 {
            vec![PluginNoteEvent {
                note: 60,
                velocity: 0.0,
                on: false,
                offset: 17,
            }]
        } else {
            Vec::new()
        };
        instrument.process(&mut left, &mut right, &events, 120.0, block * 256, true)?;
        for sample in left.iter().chain(&right) {
            peak = peak.max(sample.abs());
        }
    }
    if peak <= 0.000_000_1 {
        return Err(format!(
            "{} loaded but the current preset produced silence",
            descriptor.name
        ));
    }
    if let Some(parameter) = original.iter().find(|parameter| {
        parameter.can_automate && !parameter.read_only && parameter.step_count == 0
    }) {
        let changed = if parameter.value < 0.5 { 0.75 } else { 0.25 };
        instrument.set_parameter(parameter.id, changed)?;
        // Active instruments receive queued parameter points on the next DSP
        // block. NIH-plug also publishes its controller value at that point.
        instrument.process(&mut left, &mut right, &[], 120.0, 188 * 256, false)?;
        let current = instrument.parameters()?;
        if current
            .iter()
            .find(|item| item.id == parameter.id)
            .is_none_or(|item| (item.value - changed).abs() > 0.01)
        {
            return Err("Plugin parameter edit did not round-trip".to_string());
        }
    }
    instrument.load_state(&state)?;
    instrument.process(&mut left, &mut right, &[], 120.0, 0, false)?;
    let restored = instrument.parameters()?;
    let state_roundtrip_ok = original.iter().all(|before| {
        restored
            .iter()
            .find(|after| after.id == before.id)
            .is_some_and(|after| (before.value - after.value).abs() <= 0.01)
    });
    if !state_roundtrip_ok {
        return Err("Plugin state did not restore its original parameter values".to_string());
    }
    Ok(PluginSmokeReport {
        name: descriptor.name,
        frames: 188 * 256,
        peak,
        parameters: original.len(),
        state_bytes: state.len(),
        state_roundtrip_ok,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "Requires an installed, licensed BBC Piano PluginRef via DAW_TEST_BBC_REFERENCE"]
    fn native_bbc_offline_preparation_preserves_instance_and_first_attack() {
        let reference_path = std::env::var("DAW_TEST_BBC_REFERENCE")
            .expect("Set DAW_TEST_BBC_REFERENCE to a verified BBC Piano PluginRef JSON");
        let reference: crate::model::PluginRef =
            serde_json::from_slice(&std::fs::read(reference_path).unwrap()).unwrap();
        assert!(
            reference
                .class_id
                .eq_ignore_ascii_case("56535453616E746262632073796D7068")
        );
        assert!(!reference.state.is_empty());
        let source_state = reference.state.clone();
        let descriptor = PluginDescriptor {
            path: reference.path.into(),
            class_id: reference.class_id,
            name: reference.name,
            vendor: "Spitfire Audio".into(),
            category: "Instrument|Sampler".into(),
        };
        let mut instrument = PluginInstrument::load(&descriptor, 48_000.0, 256).unwrap();
        instrument.load_state(&source_state).unwrap();
        let instance = instrument.instance_id();
        let before = instrument.parameters().unwrap();
        instrument.prepare_offline_render().unwrap();
        assert_eq!(instrument.instance_id(), instance);
        assert!(instrument.lock_plugin().is_processing());
        assert_eq!(instrument.processed_frames, 0);
        let after = instrument.parameters().unwrap();
        for parameter in before.iter().filter(|parameter| {
            parameter.name == "Expression" || parameter.name.starts_with("Mic:")
        }) {
            assert!(after.iter().any(|current| {
                current.id == parameter.id && (current.value - parameter.value).abs() < 1e-8
            }));
        }
        let mut left = [0.0; 256];
        let mut right = [0.0; 256];
        let mut attack_peak = 0.0_f32;
        // Render immediately, with no sleeps or editor/message-loop warm-up.
        for block in 0..47 {
            let events = if block == 0 {
                vec![PluginNoteEvent {
                    note: 60,
                    velocity: 0.75,
                    on: true,
                    offset: 0,
                }]
            } else {
                Vec::new()
            };
            instrument
                .process(&mut left, &mut right, &events, 120.0, block * 256, true)
                .unwrap();
            assert!(left.iter().chain(&right).all(|sample| sample.is_finite()));
            attack_peak = left
                .iter()
                .chain(&right)
                .fold(attack_peak, |peak, sample| peak.max(sample.abs()));
        }
        assert!(
            attack_peak > 1e-4,
            "Offline Piano lost its first 250 ms attack"
        );
        assert_eq!(source_state, reference.state);
        assert_eq!(instrument.instance_id(), instance);
    }

    #[test]
    fn output_bus_copy_isolates_stereo_outputs_and_sanitizes_native_samples() {
        let buses = vec![
            AudioBusBuffer {
                active: true,
                channels: vec![vec![0.1; 4], vec![0.2; 4]],
            },
            AudioBusBuffer {
                active: true,
                channels: vec![
                    vec![0.3, f32::NAN, f32::INFINITY, -0.4],
                    vec![-0.6, 0.7, f32::NEG_INFINITY, f32::NAN],
                ],
            },
        ];
        let mut left = [9.0; 4];
        let mut right = [9.0; 4];
        copy_audio_output_bus(&buses, 1, 4, &mut left, &mut right).unwrap();
        assert_eq!(left, [0.3, 0.0, 0.0, -0.4]);
        assert_eq!(right, [-0.6, 0.7, 0.0, 0.0]);
        copy_audio_output_bus(&buses, 0, 4, &mut left, &mut right).unwrap();
        assert_eq!(left, [0.1; 4]);
        assert_eq!(right, [0.2; 4]);
        assert!(
            buses[1].channels[0][1].is_nan(),
            "Copy must not mutate native output"
        );
    }

    #[test]
    fn output_bus_copy_duplicates_mono_and_silences_inactive_or_invalid_shapes() {
        let buses = vec![
            AudioBusBuffer {
                active: true,
                channels: vec![vec![0.25, -0.25]],
            },
            AudioBusBuffer {
                active: false,
                channels: vec![vec![8.0; 2], vec![8.0; 2]],
            },
            AudioBusBuffer {
                active: true,
                channels: vec![vec![1.0]],
            },
        ];
        let mut left = [9.0; 2];
        let mut right = [9.0; 2];
        copy_audio_output_bus(&buses, 0, 2, &mut left, &mut right).unwrap();
        assert_eq!(left, [0.25, -0.25]);
        assert_eq!(right, left);
        copy_audio_output_bus(&buses, 1, 2, &mut left, &mut right).unwrap();
        assert_eq!(left, [0.0; 2]);
        assert_eq!(right, [0.0; 2]);
        for (index, frames) in [(2, 2), (3, 2), (0, 0), (0, 1)] {
            left.fill(9.0);
            right.fill(9.0);
            assert!(copy_audio_output_bus(&buses, index, frames, &mut left, &mut right).is_err());
            assert_eq!(left, [0.0; 2]);
            assert_eq!(right, [0.0; 2]);
        }
        let mut short_right = [9.0];
        assert!(copy_audio_output_bus(&buses, 0, 2, &mut left, &mut short_right).is_err());
        assert_eq!(short_right, [0.0]);
    }

    #[test]
    #[ignore = "Requires installed MT-PowerDrumKit; verifies native routing without editor/SKIP automation"]
    fn native_mt_output_buses_preserve_one_instance_and_buffer_capacity() {
        let path =
            std::env::var("MT_TEST_PLUGIN").expect("Set MT_TEST_PLUGIN to the installed VST3");
        let descriptor = PluginDescriptor {
            path: PathBuf::from(path),
            class_id: MT_OUTPUT_CLASS_ID.into(),
            name: "MT-PowerDrumKit".into(),
            vendor: "MANDA AUDIO".into(),
            category: "Instrument|Drum".into(),
        };
        let mut instrument = PluginInstrument::load(&descriptor, 48_000.0, 128).unwrap();
        let instance = instrument.instance_id();
        assert_eq!(instrument.output_bus_count(), 8);
        assert!(
            instrument
                .buffers
                .outputs
                .iter()
                .all(|bus| bus.active && bus.channels.len() == 2)
        );
        let original_state = instrument.save_state().unwrap();
        instrument.control.deactivate_output_for_test(3).unwrap();
        assert!(!instrument.lock_plugin().audio_bus_layout().unwrap().outputs[3].active);
        instrument.load_state(&original_state).unwrap();
        assert_eq!(instrument.instance_id(), instance);
        assert!(instrument.buffers.outputs.iter().all(|bus| bus.active));
        let allocations = instrument
            .buffers
            .outputs
            .iter()
            .flat_map(|bus| &bus.channels)
            .map(|channel| (channel.as_ptr(), channel.capacity()))
            .collect::<Vec<_>>();
        let mut source_left = [0.0; 128];
        let mut source_right = [0.0; 128];
        let mut bus_left = [0.0; 128];
        let mut bus_right = [0.0; 128];
        let mut observed_peak = 0.0_f32;
        for edit in 0..64 {
            let bus_index = edit % 8;
            // MT's continuous selector encodes the integer output as k/128;
            // use the interior of each interval to avoid rounding boundaries.
            instrument
                .set_parameter(41, (bus_index as f64 + 0.5) / 128.0)
                .unwrap();
            instrument
                .set_parameter(1, 0.70 + (edit % 10) as f64 / 100.0)
                .unwrap();
            instrument
                .set_parameter(14, 0.3 + (edit % 10) as f64 / 100.0)
                .unwrap();
            let frames = if edit % 2 == 0 { 31 } else { 128 };
            let event = PluginNoteEvent {
                note: 38,
                velocity: 0.8,
                on: true,
                offset: 0,
            };
            instrument
                .process_identified(
                    &mut source_left[..frames],
                    &mut source_right[..frames],
                    &[(event, edit)],
                    120.0,
                    (edit * 128) as i64,
                    true,
                )
                .unwrap();
            for bus in 0..8 {
                instrument
                    .copy_output_bus(bus, &mut bus_left[..frames], &mut bus_right[..frames])
                    .unwrap();
                assert!(
                    bus_left[..frames]
                        .iter()
                        .chain(&bus_right[..frames])
                        .all(|sample| sample.is_finite())
                );
                observed_peak = bus_left[..frames]
                    .iter()
                    .chain(&bus_right[..frames])
                    .fold(observed_peak, |peak, sample| peak.max(sample.abs()));
            }
            assert_eq!(instrument.instance_id(), instance);
            let current_allocations = instrument
                .buffers
                .outputs
                .iter()
                .flat_map(|bus| &bus.channels)
                .map(|channel| (channel.as_ptr(), channel.capacity()))
                .collect::<Vec<_>>();
            assert_eq!(
                current_allocations, allocations,
                "Final blocks must reuse preallocated buses"
            );
        }
        instrument.flush_pending_parameters().unwrap();
        let routed_state = instrument.save_state().unwrap();
        instrument.load_state(&routed_state).unwrap();
        assert_eq!(instrument.instance_id(), instance);
        let routing_value = instrument
            .parameters()
            .unwrap()
            .into_iter()
            .find(|parameter| parameter.id == 41)
            .unwrap()
            .value;
        assert!((routing_value - 7.5 / 128.0).abs() < 1e-8);
        instrument.load_state(&original_state).unwrap();
        assert_eq!(instrument.instance_id(), instance);
        eprintln!(
            "MT outputs=8 instance_retained=true buffers_reused=true observed_peak={observed_peak}; zero peak does not verify audible playback after SKIP"
        );
    }

    #[test]
    fn note_ppq_uses_integrated_beat_instead_of_reinterpreting_the_sample_clock() {
        let sample_position = 480_000;
        let bpm = 80.0;
        let ppq = event_ppq_position(sample_position, 120, 48_000.0, bpm, Some(16.0));
        assert!((ppq - (16.0 + 120.0 / 48_000.0 * 80.0 / 60.0)).abs() < 1e-12);
        assert!((ppq - event_ppq_position(sample_position, 120, 48_000.0, bpm, None)).abs() > 2.0);
        assert_eq!(event_ppq_position(24_000, 0, 48_000.0, 120.0, None), 1.0);
    }

    #[test]
    fn scan_reads_multiple_static_classes_without_a_native_binary() {
        let directory = tempfile::tempdir().unwrap();
        let bundle = directory.path().join("Example.vst3");
        let resources = bundle.join("Contents/Resources");
        std::fs::create_dir_all(&resources).unwrap();
        let metadata = serde_json::json!({
            "Name": "Example", "Version": "1.0",
            "Factory Info": { "Vendor": "Test Vendor" },
            "Compatibility": [
                { "New": "00112233445566778899AABBCCDDEEFF", "Old": ["11112222333344445555666677778888"] },
                { "New": "FFEEDDCCBBAA99887766554433221100", "Old": ["88887777666655554444333322221111"] }
            ],
            "Classes": [
                { "CID": "00112233445566778899AABBCCDDEEFF", "Category": "Audio Module Class", "Name": "Test Synth", "Sub Categories": ["Instrument", "Synth"] },
                { "CID": "102132435465768798A9BACBDCEDFE0F", "Category": "Audio Module Class", "Name": "Test Effect", "Sub Categories": ["Fx", "Delay"] },
                { "CID": "FFEEDDCCBBAA99887766554433221100", "Category": "Component Controller Class", "Name": "Controller" }
            ]
        });
        std::fs::write(
            resources.join("moduleinfo.json"),
            serde_json::to_vec(&metadata).unwrap(),
        )
        .unwrap();
        let report = scan_plugins_with_report(&[directory.path().to_path_buf(), bundle.clone()]);
        assert!(report.issues.is_empty(), "{:?}", report.issues);
        assert_eq!(report.plugins.len(), 2);
        let synth = report
            .plugins
            .iter()
            .find(|plugin| plugin.name == "Test Synth")
            .unwrap();
        assert_eq!(synth.path, bundle);
        assert_eq!(synth.vendor, "Test Vendor");
        assert!(synth.is_instrument());
        assert!(
            !report
                .plugins
                .iter()
                .any(|plugin| plugin.name == "Controller")
        );
    }

    #[test]
    fn invalid_static_metadata_is_reported_without_loading_code() {
        let directory = tempfile::tempdir().unwrap();
        let bundle = directory.path().join("Broken.VST3");
        let resources = bundle.join("Contents/Resources");
        std::fs::create_dir_all(&resources).unwrap();
        std::fs::write(resources.join("moduleinfo.json"), b"{ invalid json }").unwrap();
        let report = scan_plugins_with_report(&[bundle]);
        assert!(report.plugins.is_empty());
        assert_eq!(report.issues.len(), 1);
        assert!(report.issues[0].message.contains("Invalid module metadata"));
    }

    #[test]
    fn dangling_migration_targets_remain_rejected() {
        let directory = tempfile::tempdir().unwrap();
        let bundle = directory.path().join("Broken.vst3");
        let resources = bundle.join("Contents/Resources");
        std::fs::create_dir_all(&resources).unwrap();
        let metadata = serde_json::json!({
            "Name": "Broken",
            "Classes": [{ "CID": "00112233445566778899AABBCCDDEEFF", "Category": "Audio Module Class", "Name": "Test" }],
            "Compatibility": [{ "New": "102132435465768798A9BACBDCEDFE0F", "Old": ["11112222333344445555666677778888"] }]
        });
        std::fs::write(
            resources.join("moduleinfo.json"),
            serde_json::to_vec(&metadata).unwrap(),
        )
        .unwrap();
        let report = scan_plugins_with_report(&[bundle]);
        assert!(report.plugins.is_empty());
        assert_eq!(report.issues.len(), 1);
        assert!(report.issues[0].message.contains("not a declared class"));
    }
}
