//! Portable separation bundles and a cancellable, offline Python worker.
use crate::model::{Clip, ClipContent, Project, Track, TrackKind};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{BufRead, BufReader, Read},
    path::{Component, Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};
use uuid::Uuid;

pub const LABELS: [&str; 4] = ["vocal", "piano", "flute", "strings"];
const MAX_FRAMES: u64 = 44_100 * 60 * 30;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct BundleSource {
    pub file: String,
    pub sha256: String,
    pub name: String,
    #[serde(default)]
    pub original_sha256: String,
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SpatialRole {
    Left,
    Center,
    Right,
}

/// Spatial analysis is opt-in. `max_streams` counts estimated instrument streams,
/// excluding the original reference and the one remaining-audio stem.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct SeparationOptions {
    pub stereo_positions: bool,
    pub max_streams: u8,
}
impl Default for SeparationOptions {
    fn default() -> Self {
        Self {
            stereo_positions: false,
            max_streams: 5,
        }
    }
}
impl SeparationOptions {
    pub fn validate(self, labels: &[String]) -> Result<(), String> {
        if !(1..=5).contains(&self.max_streams) {
            return Err("Choose one to five estimated instrument streams".into());
        }
        if labels.is_empty()
            || labels.len() > usize::from(self.max_streams)
            || labels.iter().any(|label| !LABELS.contains(&label.as_str()))
            || labels.iter().collect::<HashSet<_>>().len() != labels.len()
        {
            return Err(
                "Choose distinct source categories within the instrument stream limit".into(),
            );
        }
        Ok(())
    }

    pub fn append_worker_args(self, command: &mut Command) {
        command
            .arg("--max-streams")
            .arg(self.max_streams.to_string());
        if self.stereo_positions {
            command.arg("--stereo-positions");
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct BundleStem {
    pub label: String,
    pub file: String,
    pub sha256: String,
    pub role: String,
    /// Instrument category remains one of the four model heads. An instance is
    /// spatial evidence within a category, not an extra trained instrument type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instrument: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// Descriptive original stereo location; never applied as a second pan.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pan: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spatial_role: Option<SpatialRole>,
}
impl BundleStem {
    pub fn display_label(&self) -> String {
        if let Some(name) = &self.display_name {
            return name.clone();
        }
        if let Some(position) = self.spatial_role {
            let category = match self.label.as_str() {
                "vocal" => "Vocal",
                "piano" => "Piano",
                "flute" => "Flute",
                "strings" => "Strings",
                _ => self.label.as_str(),
            };
            let position = match position {
                SpatialRole::Left => "Left",
                SpatialRole::Center => "Center",
                SpatialRole::Right => "Right",
            };
            return format!("{category} {position}");
        }
        self.label.clone()
    }
}
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Manifest {
    pub schema_version: u32,
    pub sample_rate: u32,
    pub channels: u16,
    pub frames: u64,
    pub source: BundleSource,
    pub stems: Vec<BundleStem>,
}
#[derive(Clone, Debug)]
pub struct Bundle {
    pub manifest: Manifest,
    pub directory: PathBuf,
}

pub fn file_hash(path: &Path) -> Result<String, String> {
    hash_with_cancel(path, &AtomicBool::new(false))
}
fn hash_with_cancel(path: &Path, cancelled: &AtomicBool) -> Result<String, String> {
    let mut file = File::open(path).map_err(|e| e.to_string())?;
    let mut hash = Sha256::new();
    let mut buffer = [0; 64 * 1024];
    loop {
        if cancelled.load(Ordering::Relaxed) {
            return Err("Separation cancelled".into());
        }
        let n = file.read(&mut buffer).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
    }
    Ok(format!("{:x}", hash.finalize()))
}

fn bundle_path(directory: &Path, relative: &str) -> Result<PathBuf, String> {
    let path = Path::new(relative);
    if relative.is_empty()
        || path.is_absolute()
        || relative.contains('\\')
        || relative.contains(':')
        || path
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
    {
        return Err("Separation files must stay inside their result folder".into());
    }
    let resolved = directory
        .join(path)
        .canonicalize()
        .map_err(|e| e.to_string())?;
    if !resolved.starts_with(directory) || !resolved.is_file() {
        return Err("Separation file escapes its result folder".into());
    }
    Ok(resolved)
}
type WaveReader = hound::WavReader<BufReader<File>>;
fn checked_wave(
    directory: &Path,
    name: &str,
    expected: &str,
    manifest: &Manifest,
    cancelled: &AtomicBool,
) -> Result<WaveReader, String> {
    let path = bundle_path(directory, name)?;
    if expected.len() != 64
        || !expected.bytes().all(|c| c.is_ascii_hexdigit())
        || hash_with_cancel(&path, cancelled)? != expected.to_ascii_lowercase()
    {
        return Err(format!("Separation checksum failed for {name}"));
    }
    let wave = hound::WavReader::open(path).map_err(|e| e.to_string())?;
    let spec = wave.spec();
    if spec.channels != manifest.channels
        || spec.sample_rate != manifest.sample_rate
        || u64::from(wave.duration()) != manifest.frames
        || spec.sample_format != hound::SampleFormat::Float
        || spec.bits_per_sample != 32
    {
        return Err(format!(
            "Separation WAV has incorrect format or length: {name}"
        ));
    }
    Ok(wave)
}
fn frame(reader: &mut WaveReader) -> Result<[f32; 2], String> {
    let mut samples = reader.samples::<f32>();
    let mut out = [0.0; 2];
    for sample in &mut out {
        *sample = samples
            .next()
            .ok_or("Separation audio ended early")?
            .map_err(|e| e.to_string())?;
        if !sample.is_finite() || sample.abs() > 16.0 {
            return Err("Separation audio contains invalid samples".into());
        }
    }
    Ok(out)
}

/// Read-only validation occurs on a background worker before any project edits.
pub fn validate_bundle(path: &Path, cancelled: &AtomicBool) -> Result<Bundle, String> {
    let path = path.canonicalize().map_err(|e| e.to_string())?;
    if fs::metadata(&path).map_err(|e| e.to_string())?.len() > 1024 * 1024 {
        return Err("Separation manifest is too large".into());
    }
    let manifest: Manifest = serde_json::from_slice(&fs::read(&path).map_err(|e| e.to_string())?)
        .map_err(|e| format!("Invalid separation manifest: {e}"))?;
    if ![1, 2].contains(&manifest.schema_version)
        || manifest.sample_rate != 44_100
        || manifest.channels != 2
        || !(1..=MAX_FRAMES).contains(&manifest.frames)
        || !(2..=if manifest.schema_version == 1 { 5 } else { 6 }).contains(&manifest.stems.len())
    {
        return Err(
            "Unsupported separation result; choose the manifest from Noctave or its Colab notebook"
                .into(),
        );
    }
    let directory = path.parent().ok_or("No result directory")?.to_path_buf();
    validate_stem_metadata(&manifest)?;
    let mut source = checked_wave(
        &directory,
        &manifest.source.file,
        &manifest.source.sha256,
        &manifest,
        cancelled,
    )?;
    let mut stems = manifest
        .stems
        .iter()
        .map(|s| checked_wave(&directory, &s.file, &s.sha256, &manifest, cancelled))
        .collect::<Result<Vec<_>, _>>()?;
    for i in 0..manifest.frames {
        if i.is_multiple_of(4096) && cancelled.load(Ordering::Relaxed) {
            return Err("Separation cancelled".into());
        }
        let original = frame(&mut source)?;
        let mut sum = [0.0_f64; 2];
        for stem in &mut stems {
            let samples = frame(stem)?;
            for c in 0..2 {
                sum[c] += f64::from(samples[c]);
            }
        }
        if (0..2).any(|c| (sum[c] - f64::from(original[c])).abs() > 2e-5) {
            return Err("Separation stems are not aligned with their original audio".into());
        }
    }
    Ok(Bundle {
        manifest,
        directory,
    })
}

fn validate_stem_metadata(manifest: &Manifest) -> Result<(), String> {
    let mut names = HashSet::new();
    let mut ids = HashSet::new();
    names.insert(manifest.source.file.to_ascii_lowercase());
    let mut residual_count = 0;
    let mut estimate_count = 0;
    for stem in &manifest.stems {
        if !names.insert(stem.file.to_ascii_lowercase())
            || (stem.label != "residual" && !LABELS.contains(&stem.label.as_str()))
            || stem.role
                != if stem.label == "residual" {
                    "residual"
                } else {
                    "estimate"
                }
        {
            return Err("Separation labels, roles or files are invalid".into());
        }
        let has_metadata = stem.instrument.is_some()
            || stem.instance_id.is_some()
            || stem.display_name.is_some()
            || stem.pan.is_some()
            || stem.confidence.is_some()
            || stem.parent.is_some()
            || stem.spatial_role.is_some();
        if stem.label == "residual" {
            residual_count += 1;
            if has_metadata {
                return Err(
                    "Remaining audio cannot be labelled as an identified instrument instance"
                        .into(),
                );
            }
            continue;
        }
        estimate_count += 1;
        if manifest.schema_version == 1 && has_metadata {
            return Err("Spatial instance metadata requires separation schema 2".into());
        }
        if stem
            .instrument
            .as_ref()
            .is_some_and(|category| category != &stem.label)
            || stem
                .parent
                .as_ref()
                .is_some_and(|category| category != &stem.label)
            || stem
                .pan
                .is_some_and(|pan| !pan.is_finite() || !(-1.0..=1.0).contains(&pan))
            || stem.confidence.is_some_and(|confidence| {
                !confidence.is_finite() || !(0.0..=1.0).contains(&confidence)
            })
            || stem
                .display_name
                .as_ref()
                .is_some_and(|name| !safe_display_name(name))
        {
            return Err(
                "Separation instance category, name, position or confidence is invalid".into(),
            );
        }
        if let Some(id) = &stem.instance_id
            && (id.is_empty()
                || id.len() > 64
                || !id
                    .bytes()
                    .all(|value| value.is_ascii_alphanumeric() || matches!(value, b'-' | b'_'))
                || !ids.insert(id.to_ascii_lowercase()))
        {
            return Err("Separation instance IDs must be distinct short identifiers".into());
        }
        let same_category = manifest
            .stems
            .iter()
            .filter(|other| other.label == stem.label)
            .count();
        let spatial =
            stem.instance_id.is_some() || stem.spatial_role.is_some() || same_category > 1;
        if spatial
            && (manifest.schema_version != 2
                || stem.instrument.as_deref() != Some(stem.label.as_str())
                || stem.parent.as_deref() != Some(stem.label.as_str())
                || stem.instance_id.is_none()
                || stem.spatial_role.is_none()
                || stem.pan.is_none()
                || stem.confidence.is_none())
        {
            return Err(
                "Spatial instances require a category, parent, unique ID, position and confidence"
                    .into(),
            );
        }
        if matches!(stem.spatial_role, Some(SpatialRole::Left))
            && stem.pan.is_some_and(|pan| pan > 0.0)
            || matches!(stem.spatial_role, Some(SpatialRole::Right))
                && stem.pan.is_some_and(|pan| pan < 0.0)
        {
            return Err("Separation left/right labels disagree with their stereo position".into());
        }
        if manifest.schema_version == 1 && same_category != 1 {
            return Err("Separation schema 1 categories must be unique".into());
        }
    }
    if residual_count != 1 {
        return Err("Separation result needs exactly one remaining-audio track".into());
    }
    if estimate_count == 0 || estimate_count > if manifest.schema_version == 1 { 4 } else { 5 } {
        return Err("Separation result exceeds its estimated instrument stream limit".into());
    }
    Ok(())
}

fn safe_display_name(name: &str) -> bool {
    !name.trim().is_empty() && name.chars().count() <= 80
        && name.chars().all(|value| !value.is_control() && !matches!(value, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '/' | '\\' | '<' | '>' | '|'))
}

#[derive(Debug)]
pub struct PreparedImport {
    pub tracks: Vec<Track>,
    pub created_files: Vec<PathBuf>,
    committed: bool,
}
impl PreparedImport {
    pub fn cleanup(&self) {
        for path in &self.created_files {
            let _ = fs::remove_file(path);
        }
    }
    pub fn take_tracks(&mut self) -> Vec<Track> {
        self.committed = true;
        std::mem::take(&mut self.tracks)
    }
}
impl Drop for PreparedImport {
    fn drop(&mut self) {
        if !self.committed {
            self.cleanup();
        }
    }
}

/// Build new tracks independently of mutable project state. Existing clips and
/// MIDI are never copied over later edits when the background import finishes.
pub fn prepare_import(
    bundle: &Bundle,
    project: &Project,
    directory: &Path,
    start: f64,
    cancelled: &AtomicBool,
) -> Result<PreparedImport, String> {
    validate_stem_metadata(&bundle.manifest)?;
    let mut staging = Project::new();
    staging.bpm = project.bpm;
    staging.tempo_map = project.tempo_map.clone();
    staging.time_signature = project.time_signature;
    let mut result = PreparedImport {
        tracks: Vec::new(),
        created_files: Vec::new(),
        committed: false,
    };
    let rows = std::iter::once((
        "Original",
        bundle.manifest.source.file.as_str(),
        bundle.manifest.source.sha256.as_str(),
        true,
    ))
    .chain(
        bundle
            .manifest
            .stems
            .iter()
            .map(|s| (s.label.as_str(), s.file.as_str(), s.sha256.as_str(), false)),
    );
    for (label, name, expected_hash, muted) in rows {
        let operation = (|| {
            if cancelled.load(Ordering::Relaxed) {
                return Err("Separation cancelled".to_string());
            }
            let id = staging.add_track(TrackKind::Audio);
            let source = bundle_path(&bundle.directory, name)?;
            let clip = staging.import_wav(source, id, start, directory)?;
            let track = staging.find_track_mut(id).ok_or("Missing import track")?;
            let stem = bundle.manifest.stems.iter().find(|stem| stem.file == name);
            track.name = if label == "Original" {
                "Original · separation reference".into()
            } else if label == "residual" {
                "Remaining audio".into()
            } else {
                format!(
                    "Separated · {}",
                    stem.map_or_else(|| label.to_string(), BundleStem::display_label)
                )
            };
            track.role = Some(label.into());
            track.muted = muted;
            track.gain = 1.0;
            // The stem WAV already contains its measured original L/R balance.
            // Applying its descriptive pan would move the source a second time.
            track.pan = 0.0;
            let target = track
                .clips
                .iter()
                .find(|c| c.id == clip)
                .ok_or("Missing import clip")?;
            let ClipContent::Audio { path, .. } = &target.content else {
                return Err("Missing audio".into());
            };
            let copied = Project::resolve_audio_path(path, directory);
            result.created_files.push(copied.clone());
            if hash_with_cancel(&copied, cancelled)? != expected_hash.to_ascii_lowercase() {
                return Err("Separation output changed before it could be imported".into());
            }
            let wave = crate::model::load_wave(&copied)?;
            let duration = wave.duration_seconds();
            let target = track
                .clips
                .iter_mut()
                .find(|c| c.id == clip)
                .ok_or("Missing import clip")?;
            target.length_beats = project.advance_beats(start, duration) - start;
            if let ClipContent::Audio {
                peaks,
                source_duration_seconds,
                ..
            } = &mut target.content
            {
                *peaks = wave.peaks(512);
                *source_duration_seconds = duration;
            }
            result.tracks.push(track.clone());
            Ok(())
        })();
        if let Err(error) = operation {
            result.cleanup();
            return Err(error);
        }
    }
    Ok(result)
}

/// Trim a selected clip using source offsets and the project's tempo timeline.
pub fn write_clip_input(
    project: &Project,
    clip: &Clip,
    directory: &Path,
    destination: &Path,
    cancelled: &AtomicBool,
) -> Result<(), String> {
    if cancelled.load(Ordering::Relaxed) {
        return Err("Separation cancelled".into());
    }
    let ClipContent::Audio { path, .. } = &clip.content else {
        return Err("Select an audio clip".into());
    };
    let seconds = project.seconds_between(clip.start_beat, clip.end_beat());
    if !(0.0..=1800.0).contains(&seconds) || seconds == 0.0 {
        return Err("Choose audio of up to 30 minutes".into());
    }
    if destination.exists() {
        return Err("Separation input already exists".into());
    }
    let path = Project::resolve_audio_path(path, directory);
    let mut reader = hound::WavReader::open(&path)
        .map_err(|e| format!("Cannot read WAV {}: {e}", path.display()))?;
    let source_spec = reader.spec();
    if ![1, 2].contains(&source_spec.channels) || source_spec.sample_rate == 0 {
        return Err("Only mono and stereo WAV with a nonzero sample rate are supported".into());
    }
    let scale = match source_spec.sample_format {
        hound::SampleFormat::Float if source_spec.bits_per_sample == 32 => 1.0,
        hound::SampleFormat::Int if [8, 16, 24, 32].contains(&source_spec.bits_per_sample) => {
            (1_u64 << (source_spec.bits_per_sample - 1)) as f32
        }
        _ => return Err("Unsupported separation WAV encoding".into()),
    };
    if !reader.len().is_multiple_of(u32::from(source_spec.channels)) {
        return Err("WAV contains an incomplete audio frame".into());
    }
    let offset_seconds = clip.source_offset_beats * 60.0 / project.bpm;
    if !offset_seconds.is_finite() || offset_seconds < 0.0 {
        return Err("Invalid selected source offset".into());
    }
    let first = (offset_seconds * f64::from(source_spec.sample_rate)).round() as u64;
    let total = u64::from(reader.duration());
    let frames = ((seconds * f64::from(source_spec.sample_rate)).round() as u64)
        .min(total.saturating_sub(first));
    if frames == 0 {
        return Err("Selected clip has no source audio".into());
    }
    if cancelled.load(Ordering::Relaxed) {
        return Err("Separation cancelled".into());
    }
    // Seek to the visible window instead of decoding the full source into RAM.
    reader.seek(first as u32).map_err(|e| e.to_string())?;
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: source_spec.sample_rate,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let temporary = destination.with_file_name(format!("input-{}.partial.wav", Uuid::new_v4()));
    let operation = (|| {
        let file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
            .map_err(|e| e.to_string())?;
        let mut writer = hound::WavWriter::new(file, spec).map_err(|e| e.to_string())?;
        let count = frames * u64::from(source_spec.channels);
        let mut written = 0_u64;
        let mut append = |sample: f32| -> Result<(), String> {
            if written.is_multiple_of(4096) && cancelled.load(Ordering::Relaxed) {
                return Err("Separation cancelled".into());
            }
            if !sample.is_finite() {
                return Err("WAV contains non-finite samples in the selected audio".into());
            }
            writer.write_sample(sample).map_err(|e| e.to_string())?;
            if source_spec.channels == 1 {
                writer.write_sample(sample).map_err(|e| e.to_string())?;
            }
            written += 1;
            Ok(())
        };
        match source_spec.sample_format {
            hound::SampleFormat::Float => {
                for sample in reader.samples::<f32>().take(count as usize) {
                    append(sample.map_err(|e| e.to_string())?)?;
                }
            }
            hound::SampleFormat::Int => {
                for sample in reader.samples::<i32>().take(count as usize) {
                    append(sample.map_err(|e| e.to_string())? as f32 / scale)?;
                }
            }
        }
        if written != count {
            return Err("WAV ended before the selected audio window".into());
        }
        if cancelled.load(Ordering::Relaxed) {
            return Err("Separation cancelled".into());
        }
        writer.finalize().map_err(|e| e.to_string())?;
        // Both paths are in the job folder. Linking the finalized file publishes
        // it atomically and refuses to replace a concurrently created input.
        fs::hard_link(&temporary, destination).map_err(|e| e.to_string())?;
        let _ = fs::remove_file(&temporary);
        Ok(())
    })();
    if operation.is_err() {
        let _ = fs::remove_file(temporary);
    }
    operation
}

#[derive(Default)]
pub struct ProcessControl {
    pub cancelled: AtomicBool,
    child: Mutex<Option<Child>>,
}
impl ProcessControl {
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
        if let Ok(mut child) = self.child.lock()
            && let Some(child) = child.as_mut()
        {
            let _ = child.kill();
        }
    }
}
#[derive(Clone, Debug, Deserialize)]
pub struct WorkerEvent {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub phase: String,
    pub percent: Option<f32>,
    #[serde(default)]
    pub message: String,
    pub manifest: Option<PathBuf>,
}
pub fn hidden_command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    command
}

pub fn run_worker(
    command: &mut Command,
    control: &ProcessControl,
    mut emit: impl FnMut(WorkerEvent),
) -> Result<(), String> {
    command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Attach before a Python launcher can create descendants.
        command.creation_flags(0x08000000 | 0x00000004 | 0x00004000);
    }
    #[cfg(windows)]
    let lifetime_job;
    let (stdout, stderr) = {
        let mut guard = control.child.lock().map_err(|e| e.to_string())?;
        if control.cancelled.load(Ordering::Relaxed) {
            return Err("Separation cancelled".into());
        }
        let mut child = command
            .spawn()
            .map_err(|e| format!("Cannot start audio separator: {e}"))?;
        #[cfg(windows)]
        {
            match ProcessJob::attach(&child) {
                Ok(job) => lifetime_job = job,
                Err(error) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(error);
                }
            }
        }
        let stdout = child.stdout.take().ok_or("No separator progress output")?;
        let stderr = child
            .stderr
            .take()
            .ok_or("No separator diagnostic output")?;
        *guard = Some(child);
        (stdout, stderr)
    };
    let (sender, receiver) = std::sync::mpsc::channel();
    let reader = thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if line.len() <= 64 * 1024
                && let Ok(event) = serde_json::from_str::<WorkerEvent>(&line)
            {
                let _ = sender.send(event);
            }
        }
    });
    let diagnostics = thread::spawn(move || {
        let mut tail = String::new();
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            tail.push_str(&line);
            tail.push('\n');
            if tail.len() > 16 * 1024 {
                let cut = tail
                    .char_indices()
                    .map(|(i, _)| i)
                    .find(|i| *i >= tail.len() - 8 * 1024)
                    .unwrap_or(tail.len());
                tail.drain(..cut);
            }
        }
        tail
    });
    let mut reported_error = None;
    let status = loop {
        for event in receiver.try_iter() {
            if event.kind == "error" {
                reported_error = Some(event.message.clone());
            }
            emit(event);
        }
        let status = control
            .child
            .lock()
            .map_err(|e| e.to_string())?
            .as_mut()
            .ok_or("Separator stopped")?
            .try_wait()
            .map_err(|e| e.to_string())?;
        if let Some(status) = status {
            break status;
        }
        thread::sleep(Duration::from_millis(50));
    };
    // Close the job before joining pipe readers: a cancelled installer may
    // have descendants that still hold stdout/stderr open.
    #[cfg(windows)]
    drop(lifetime_job);
    let _ = reader.join();
    for event in receiver.try_iter() {
        if event.kind == "error" {
            reported_error = Some(event.message.clone());
        }
        emit(event);
    }
    let diagnostics = diagnostics.join().unwrap_or_default();
    control.child.lock().map_err(|e| e.to_string())?.take();
    if control.cancelled.load(Ordering::Relaxed) {
        return Err("Separation cancelled; completed chunks can be resumed".into());
    }
    if !status.success() {
        return Err(format!(
            "Audio separator failed. {}",
            reported_error
                .filter(|e| !e.is_empty())
                .unwrap_or(diagnostics)
                .trim()
        ));
    }
    Ok(())
}

/// Child installers and decoders belong to the job too. Windows releases this
/// handle on application exit, including abnormal exit, preventing orphaned
/// Python/pip processes from keeping RAM or download activity alive.
#[cfg(windows)]
pub(crate) struct ProcessJob(windows_sys::Win32::Foundation::HANDLE);
#[cfg(windows)]
impl ProcessJob {
    fn attach(child: &Child) -> Result<Self, String> {
        let job = Self::attach_running(child)?;
        Self::resume_child(child.id())?;
        Ok(job)
    }

    pub(crate) fn attach_running(child: &Child) -> Result<Self, String> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::JobObjects::*;
        let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if job.is_null() {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let job = Self(job);
        let info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION {
            BasicLimitInformation: JOBOBJECT_BASIC_LIMIT_INFORMATION {
                LimitFlags: JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
                ..Default::default()
            },
            ..Default::default()
        };
        let configured = unsafe {
            SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const std::ffi::c_void,
                std::mem::size_of_val(&info) as u32,
            )
        };
        if configured == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let assigned = unsafe { AssignProcessToJobObject(job.0, child.as_raw_handle()) };
        if assigned == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        Ok(job)
    }

    fn resume_child(pid: u32) -> Result<(), String> {
        use windows_sys::Win32::{
            Foundation::{CloseHandle, INVALID_HANDLE_VALUE},
            System::{Diagnostics::ToolHelp::*, Threading::*},
        };
        let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
        if snapshot == INVALID_HANDLE_VALUE {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let mut entry = THREADENTRY32 {
            dwSize: std::mem::size_of::<THREADENTRY32>() as u32,
            ..Default::default()
        };
        let mut found = unsafe { Thread32First(snapshot, &mut entry) };
        let mut outcome = Err("Cannot start the protected separator worker".into());
        while found != 0 {
            if entry.th32OwnerProcessID == pid {
                let thread = unsafe { OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID) };
                if !thread.is_null() {
                    let result = unsafe { ResumeThread(thread) };
                    unsafe {
                        CloseHandle(thread);
                    }
                    outcome = if result != u32::MAX {
                        Ok(())
                    } else {
                        Err(std::io::Error::last_os_error().to_string())
                    };
                }
                break;
            }
            found = unsafe { Thread32Next(snapshot, &mut entry) };
        }
        unsafe {
            CloseHandle(snapshot);
        }
        outcome
    }
}
#[cfg(windows)]
impl Drop for ProcessJob {
    fn drop(&mut self) {
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.0);
        }
    }
}

pub fn unique_job(root: &Path) -> Result<PathBuf, String> {
    let path = root
        .join("separation-jobs")
        .join(Uuid::new_v4().to_string());
    fs::create_dir_all(&path).map_err(|e| e.to_string())?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tempo::{TempoCurve, TempoPoint};

    pub(crate) fn fixture(directory: &Path) -> PathBuf {
        fs::create_dir_all(directory).unwrap();
        let frames = 1024;
        let original: Vec<[f32; 2]> = (0..frames)
            .map(|i| [(i as f32 * 0.03).sin() * 0.2, (i as f32 * 0.05).cos() * 0.3])
            .collect();
        let write = |name: &str, scale: f32| {
            let path = directory.join(name);
            let mut writer = hound::WavWriter::create(
                &path,
                hound::WavSpec {
                    channels: 2,
                    sample_rate: 44100,
                    bits_per_sample: 32,
                    sample_format: hound::SampleFormat::Float,
                },
            )
            .unwrap();
            for frame in &original {
                for value in frame {
                    writer.write_sample(value * scale).unwrap();
                }
            }
            writer.finalize().unwrap();
            file_hash(&path).unwrap()
        };
        let original_hash = write("original.wav", 1.0);
        let mut stems = Vec::new();
        for (label, scale) in [
            ("vocal", 0.1),
            ("piano", 0.2),
            ("flute", 0.3),
            ("strings", 0.15),
            ("residual", 0.25),
        ] {
            let file = format!("raw-{label}.wav");
            stems.push(BundleStem {
                label: label.into(),
                sha256: write(&file, scale),
                file,
                role: if label == "residual" {
                    "residual"
                } else {
                    "estimate"
                }
                .into(),
                ..Default::default()
            });
        }
        let manifest = Manifest {
            schema_version: 1,
            sample_rate: 44100,
            channels: 2,
            frames: frames as u64,
            source: BundleSource {
                file: "original.wav".into(),
                sha256: original_hash,
                name: "Stereo fixture".into(),
                original_sha256: String::new(),
            },
            stems,
        };
        let path = directory.join("manifest.json");
        fs::write(&path, serde_json::to_vec_pretty(&manifest).unwrap()).unwrap();
        path
    }

    #[test]
    fn portable_bundle_preserves_stereo_and_imports_without_replacing_existing_midi() {
        let temp = tempfile::tempdir().unwrap();
        let path = fixture(&temp.path().join("bundle"));
        let cancelled = AtomicBool::new(false);
        let bundle = validate_bundle(&path, &cancelled).unwrap();
        let mut project = Project::new();
        let id = project.add_track(TrackKind::Midi);
        project.find_track_mut(id).unwrap().gain = 0.37;
        let before = serde_json::to_vec(&project).unwrap();
        let imported = prepare_import(
            &bundle,
            &project,
            &temp.path().join("session"),
            4.0,
            &cancelled,
        )
        .unwrap();
        assert_eq!(serde_json::to_vec(&project).unwrap(), before);
        assert_eq!(imported.tracks.len(), 6);
        assert!(imported.tracks[0].muted);
        assert!(
            imported.tracks[1..]
                .iter()
                .all(|t| !t.muted && t.gain == 1.0)
        );
        for track in &imported.tracks {
            assert_eq!(track.clips[0].start_beat, 4.0);
        }
        let ClipContent::Audio { path, .. } = &imported.tracks[2].clips[0].content else {
            panic!()
        };
        let wave = crate::model::load_wave(Project::resolve_audio_path(
            path,
            temp.path().join("session"),
        ))
        .unwrap();
        assert_ne!(wave.samples[0][0], wave.samples[0][1]);
        assert_eq!(
            file_hash(&temp.path().join("bundle/raw-piano.wav")).unwrap(),
            file_hash(&Project::resolve_audio_path(
                path,
                temp.path().join("session")
            ))
            .unwrap()
        );
        imported.cleanup();
        assert!(imported.created_files.iter().all(|p| !p.exists()));
    }
    #[test]
    fn invalid_paths_hashes_roles_and_alignment_are_rejected_before_import() {
        let temp = tempfile::tempdir().unwrap();
        let path = fixture(temp.path());
        let original = fs::read(&path).unwrap();
        for mode in 0..4 {
            let mut doc: Manifest = serde_json::from_slice(&original).unwrap();
            match mode {
                0 => doc.stems[0].file = "../outside.wav".into(),
                1 => doc.stems[0].sha256 = "0".repeat(64),
                2 => doc.stems[0].role = "residual".into(),
                _ => doc.frames += 1,
            }
            fs::write(&path, serde_json::to_vec(&doc).unwrap()).unwrap();
            assert!(validate_bundle(&path, &AtomicBool::new(false)).is_err());
        }
        let mut doc: Manifest = serde_json::from_slice(&original).unwrap();
        let target = temp.path().join(&doc.stems[0].file);
        let mut writer = hound::WavWriter::create(
            &target,
            hound::WavSpec {
                channels: 2,
                sample_rate: 44100,
                bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float,
            },
        )
        .unwrap();
        for _ in 0..doc.frames * 2 {
            writer.write_sample(0.5_f32).unwrap();
        }
        writer.finalize().unwrap();
        doc.stems[0].sha256 = file_hash(&target).unwrap();
        fs::write(&path, serde_json::to_vec(&doc).unwrap()).unwrap();
        assert!(
            validate_bundle(&path, &AtomicBool::new(false))
                .unwrap_err()
                .contains("aligned")
        );
    }

    fn spatial_fixture(directory: &Path) -> PathBuf {
        let path = fixture(directory);
        let mut manifest: Manifest = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        manifest.schema_version = 2;
        let parent = manifest.stems.remove(2);
        let parent_path = directory.join(&parent.file);
        let write_child = |suffix: &str, scale: f32, pan: f32, position: SpatialRole| {
            let mut original = hound::WavReader::open(&parent_path).unwrap();
            let file = format!("raw-flute-{suffix}.wav");
            let target = directory.join(&file);
            let mut wave = hound::WavWriter::create(&target, original.spec()).unwrap();
            for value in original.samples::<f32>() {
                wave.write_sample(value.unwrap() * scale).unwrap();
            }
            wave.finalize().unwrap();
            BundleStem {
                label: "flute".into(),
                file,
                sha256: file_hash(&target).unwrap(),
                role: "estimate".into(),
                instrument: Some("flute".into()),
                instance_id: Some(format!("flute-{suffix}")),
                display_name: Some(format!(
                    "Flute {}",
                    if suffix == "left" { "Left" } else { "Right" }
                )),
                pan: Some(pan),
                confidence: Some(0.9),
                parent: Some("flute".into()),
                spatial_role: Some(position),
            }
        };
        manifest
            .stems
            .insert(2, write_child("left", 1.0 / 3.0, -0.6, SpatialRole::Left));
        manifest
            .stems
            .insert(3, write_child("right", 2.0 / 3.0, 0.4, SpatialRole::Right));
        fs::write(&path, serde_json::to_vec_pretty(&manifest).unwrap()).unwrap();
        path
    }

    #[test]
    fn schema_two_imports_five_streams_with_same_instrument_without_double_panning() {
        let temp = tempfile::tempdir().unwrap();
        let bundle_dir = temp.path().join("bundle");
        let manifest = spatial_fixture(&bundle_dir);
        let original_hash = file_hash(&bundle_dir.join("original.wav")).unwrap();
        let cancelled = AtomicBool::new(false);
        let bundle = validate_bundle(&manifest, &cancelled).unwrap();
        assert_eq!(
            bundle
                .manifest
                .stems
                .iter()
                .filter(|stem| stem.role == "estimate")
                .count(),
            5
        );
        let mut project = Project::new();
        let id = project.add_track(TrackKind::Midi);
        project.find_track_mut(id).unwrap().pan = 0.8;
        let before = serde_json::to_vec(&project).unwrap();
        let prepared = prepare_import(
            &bundle,
            &project,
            &temp.path().join("session"),
            6.0,
            &cancelled,
        )
        .unwrap();
        assert_eq!(serde_json::to_vec(&project).unwrap(), before);
        assert_eq!(prepared.tracks.len(), 7);
        assert!(prepared.tracks[0].muted);
        for track in &prepared.tracks {
            assert_eq!(track.pan, 0.0, "Stereo location is already in the WAV");
            assert_eq!(track.gain, 1.0);
            assert_eq!(track.clips[0].start_beat, 6.0);
        }
        let flutes: Vec<_> = prepared
            .tracks
            .iter()
            .filter(|track| track.role.as_deref() == Some("flute"))
            .collect();
        assert_eq!(flutes.len(), 2);
        assert!(flutes[0].name.contains("Flute Left"));
        assert!(flutes[1].name.contains("Flute Right"));
        for (track, child) in flutes.iter().zip(["left", "right"]) {
            let ClipContent::Audio { path, .. } = &track.clips[0].content else {
                panic!()
            };
            assert_eq!(
                file_hash(&Project::resolve_audio_path(
                    path,
                    temp.path().join("session")
                ))
                .unwrap(),
                file_hash(&bundle_dir.join(format!("raw-flute-{child}.wav"))).unwrap()
            );
        }
        assert_eq!(
            file_hash(&bundle_dir.join("original.wav")).unwrap(),
            original_hash
        );
    }

    #[test]
    fn schema_two_rejects_ambiguous_identity_unsafe_labels_and_wrong_spatial_metadata() {
        let temp = tempfile::tempdir().unwrap();
        let path = spatial_fixture(temp.path());
        let original: Manifest = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        for variant in 0..21 {
            let mut manifest = original.clone();
            let stem = &mut manifest.stems[2];
            match variant {
                0 => stem.pan = Some(1.01),
                1 => stem.pan = Some(-1.01),
                2 => stem.confidence = Some(-0.01),
                3 => stem.confidence = Some(1.01),
                4 => stem.instance_id = None,
                5 => stem.instance_id = Some("FLUTE-RIGHT".into()),
                6 => stem.instrument = Some("piano".into()),
                7 => stem.parent = Some("strings".into()),
                8 => stem.pan = Some(0.2),
                9 => stem.display_name = Some("Flute\nLeft".into()),
                10 => stem.display_name = Some("\u{202e}Flute Left".into()),
                11 => stem.display_name = Some("Flute/Left".into()),
                12 => stem.display_name = Some("X".repeat(81)),
                13 => stem.confidence = None,
                14 => stem.spatial_role = None,
                15 => stem.instrument = None,
                16 => stem.parent = None,
                17 => stem.instance_id = Some("../flute".into()),
                18 => stem.file = manifest.source.file.to_uppercase(),
                19 => manifest.stems.last_mut().unwrap().instrument = Some("flute".into()),
                _ => manifest.stems.last_mut().unwrap().pan = Some(0.0),
            }
            fs::write(&path, serde_json::to_vec(&manifest).unwrap()).unwrap();
            assert!(
                validate_bundle(&path, &AtomicBool::new(false)).is_err(),
                "variant {variant}"
            );
        }
        for number in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let mut manifest = original.clone();
            manifest.stems[2].pan = Some(number);
            assert!(validate_stem_metadata(&manifest).is_err());
            manifest.stems[2].pan = Some(-0.4);
            manifest.stems[2].confidence = Some(number);
            assert!(validate_stem_metadata(&manifest).is_err());
        }
    }

    #[test]
    fn schema_two_limits_stream_count_and_never_promotes_remaining_audio_to_an_instrument() {
        let temp = tempfile::tempdir().unwrap();
        let path = spatial_fixture(temp.path());
        let mut manifest: Manifest = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let mut extra = manifest.stems[2].clone();
        extra.instance_id = Some("flute-center".into());
        extra.file = "extra.wav".into();
        manifest.stems.insert(0, extra);
        fs::write(&path, serde_json::to_vec(&manifest).unwrap()).unwrap();
        assert!(validate_bundle(&path, &AtomicBool::new(false)).is_err());
        manifest.stems.remove(0);
        let residual = manifest.stems.last().unwrap().clone();
        let mut second = residual.clone();
        second.file = "remaining-second.wav".into();
        manifest.stems.pop();
        manifest.stems.pop();
        manifest.stems.push(residual);
        manifest.stems.push(second);
        assert!(validate_stem_metadata(&manifest).is_err());
        manifest.stems.pop();
        manifest.stems.last_mut().unwrap().spatial_role = Some(SpatialRole::Center);
        assert!(validate_stem_metadata(&manifest).is_err());
        let value = serde_json::json!({"label":"flute","file":"a.wav","sha256":"x","role":"estimate","spatial_role":"unassigned"});
        assert!(serde_json::from_value::<BundleStem>(value).is_err());
    }

    #[test]
    fn schema_one_remains_unchanged_and_rejects_undeclared_spatial_fields() {
        let temp = tempfile::tempdir().unwrap();
        let path = fixture(temp.path());
        let mut manifest: Manifest = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert!(manifest.stems.iter().all(|stem| stem.instance_id.is_none()));
        assert!(validate_bundle(&path, &AtomicBool::new(false)).is_ok());
        manifest.stems[0].pan = Some(0.1);
        fs::write(&path, serde_json::to_vec(&manifest).unwrap()).unwrap();
        assert!(validate_bundle(&path, &AtomicBool::new(false)).is_err());
    }

    #[test]
    fn spatial_options_validate_category_budget_and_write_explicit_worker_arguments() {
        let labels = vec!["piano".to_string(), "flute".to_string()];
        assert!(SeparationOptions::default().validate(&labels).is_ok());
        for max_streams in [0, 1, 6, u8::MAX] {
            assert!(
                SeparationOptions {
                    stereo_positions: true,
                    max_streams
                }
                .validate(&labels)
                .is_err()
            );
        }
        assert!(SeparationOptions::default().validate(&[]).is_err());
        assert!(
            SeparationOptions::default()
                .validate(&["flute".into(), "flute".into()])
                .is_err()
        );
        assert!(
            SeparationOptions::default()
                .validate(&["clarinet".into()])
                .is_err()
        );
        let mut command = Command::new("python");
        SeparationOptions {
            stereo_positions: true,
            max_streams: 5,
        }
        .append_worker_args(&mut command);
        assert_eq!(
            command.get_args().collect::<Vec<_>>(),
            ["--max-streams", "5", "--stereo-positions"]
        );
        let mut default_command = Command::new("python");
        SeparationOptions::default().append_worker_args(&mut default_command);
        assert_eq!(
            default_command.get_args().collect::<Vec<_>>(),
            ["--max-streams", "5"]
        );
    }

    #[test]
    fn spatial_display_labels_derive_position_without_changing_instrument_category() {
        let stem = BundleStem {
            label: "flute".into(),
            spatial_role: Some(SpatialRole::Right),
            ..Default::default()
        };
        assert_eq!(stem.display_label(), "Flute Right");
        assert_eq!(stem.label, "flute");
        let plain = BundleStem {
            label: "piano".into(),
            ..Default::default()
        };
        assert_eq!(plain.display_label(), "piano");
    }
    #[test]
    fn selected_audio_uses_visible_duration_across_tempo_changes_and_source_offset() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("source.wav");
        let mut writer = hound::WavWriter::create(
            &source,
            hound::WavSpec {
                channels: 2,
                sample_rate: 1000,
                bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float,
            },
        )
        .unwrap();
        for i in 0..5000 {
            writer.write_sample(i as f32 / 5000.).unwrap();
            writer.write_sample(-(i as f32) / 5000.).unwrap();
        }
        writer.finalize().unwrap();
        let original = fs::read(&source).unwrap();
        let mut project = Project::new();
        project.bpm = 120.;
        project
            .set_tempo_map(vec![TempoPoint::new(4., 60., TempoCurve::Step)])
            .unwrap();
        let id = project.add_track(TrackKind::Audio);
        project.add_recorded_audio(&source, id, 4., None).unwrap();
        let clip = &mut project.find_track_mut(id).unwrap().clips[0];
        clip.source_offset_beats = 2.;
        clip.length_beats = 2.;
        let clip = clip.clone();
        let dest = temp.path().join("input.wav");
        write_clip_input(&project, &clip, temp.path(), &dest, &AtomicBool::new(false)).unwrap();
        let output = crate::model::load_wave(&dest).unwrap();
        assert_eq!(output.samples.len(), 2000);
        assert_eq!(output.samples[0], [0.2, -0.2]);
        assert_eq!(fs::read(&source).unwrap(), original);
        let cancel_dest = temp.path().join("cancelled.wav");
        assert!(
            write_clip_input(
                &project,
                &clip,
                temp.path(),
                &cancel_dest,
                &AtomicBool::new(true)
            )
            .is_err()
        );
        assert!(!cancel_dest.exists());
    }
    #[test]
    fn selected_audio_reads_only_its_window_and_checks_cancel_and_duration_before_open() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("long-source.wav");
        // A large declared source with a damaged, unreadable tail proves that
        // extracting the intact selected window does not decode the whole WAV.
        // No large file or recording-sized allocation is needed for this test.
        let declared_frames = 100_000_000_u32;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + declared_frames * 4).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16_u32.to_le_bytes());
        bytes.extend_from_slice(&3_u16.to_le_bytes());
        bytes.extend_from_slice(&1_u16.to_le_bytes());
        bytes.extend_from_slice(&1000_u32.to_le_bytes());
        bytes.extend_from_slice(&4000_u32.to_le_bytes());
        bytes.extend_from_slice(&4_u16.to_le_bytes());
        bytes.extend_from_slice(&32_u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&(declared_frames * 4).to_le_bytes());
        for value in [f32::NAN, f32::NAN, 0.25, -0.5, 0.75, f32::NAN] {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        fs::write(&source, &bytes).unwrap();
        assert_eq!(
            hound::WavReader::open(&source).unwrap().duration(),
            declared_frames
        );
        let mut project = Project::new();
        project.bpm = 120.0;
        let mut clip = Clip {
            id: Uuid::new_v4(),
            name: "Short selected window".into(),
            start_beat: 0.0,
            length_beats: 0.006,
            source_offset_beats: 0.004,
            locked: false,
            source_clip: None,
            audio_edit: Default::default(),
            warp_source: None,
            midi_controls: Vec::new(),
            content: ClipContent::Audio {
                path: "long-source.wav".into(),
                peaks: Vec::new(),
                source_duration_seconds: f64::from(declared_frames) / 1000.0,
            },
        };
        let destination = temp.path().join("selected.wav");
        write_clip_input(
            &project,
            &clip,
            temp.path(),
            &destination,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(
            crate::model::load_wave(&destination).unwrap().samples,
            vec![[0.25; 2], [-0.5; 2], [0.75; 2]]
        );
        assert_eq!(fs::read(&source).unwrap(), bytes);
        // An existing destination remains intact, including its bytes.
        let output = fs::read(&destination).unwrap();
        assert!(
            write_clip_input(
                &project,
                &clip,
                temp.path(),
                &destination,
                &AtomicBool::new(false)
            )
            .unwrap_err()
            .contains("already exists")
        );
        assert_eq!(fs::read(&destination).unwrap(), output);
        clip.content = ClipContent::Audio {
            path: "missing.wav".into(),
            peaks: Vec::new(),
            source_duration_seconds: 0.0,
        };
        let cancelled = temp.path().join("cancelled.wav");
        assert!(
            write_clip_input(
                &project,
                &clip,
                temp.path(),
                &cancelled,
                &AtomicBool::new(true)
            )
            .unwrap_err()
            .contains("cancelled")
        );
        clip.length_beats = 3602.0;
        assert!(
            write_clip_input(
                &project,
                &clip,
                temp.path(),
                &cancelled,
                &AtomicBool::new(false)
            )
            .unwrap_err()
            .contains("30 minutes")
        );
        assert!(!cancelled.exists());
    }
    #[test]
    fn selected_audio_pcm_scaling_and_mono_duplication_match_the_project_decoder() {
        let temp = tempfile::tempdir().unwrap();
        let project = Project::new();
        for bits_per_sample in [8, 16, 24, 32] {
            for channels in [1, 2] {
                let name = format!("pcm-{bits_per_sample}-{channels}.wav");
                let source = temp.path().join(&name);
                let mut writer = hound::WavWriter::create(
                    &source,
                    hound::WavSpec {
                        channels,
                        sample_rate: 1000,
                        bits_per_sample,
                        sample_format: hound::SampleFormat::Int,
                    },
                )
                .unwrap();
                let quarter = (1_i64 << (bits_per_sample - 3)) as i32;
                for frame in 0..20 {
                    for channel in 0..channels {
                        writer
                            .write_sample(if (frame + channel).is_multiple_of(2) {
                                quarter
                            } else {
                                -quarter
                            })
                            .unwrap();
                    }
                }
                writer.finalize().unwrap();
                let expected = crate::model::load_wave(&source).unwrap();
                let clip = Clip {
                    id: Uuid::new_v4(),
                    name: name.clone(),
                    start_beat: 0.0,
                    length_beats: 0.01 * project.bpm / 60.0,
                    source_offset_beats: 0.005 * project.bpm / 60.0,
                    locked: false,
                    source_clip: None,
                    audio_edit: Default::default(),
                    warp_source: None,
                    midi_controls: Vec::new(),
                    content: ClipContent::Audio {
                        path: name,
                        peaks: Vec::new(),
                        source_duration_seconds: expected.duration_seconds(),
                    },
                };
                let destination = temp
                    .path()
                    .join(format!("selected-{bits_per_sample}-{channels}.wav"));
                write_clip_input(
                    &project,
                    &clip,
                    temp.path(),
                    &destination,
                    &AtomicBool::new(false),
                )
                .unwrap();
                let selected = crate::model::load_wave(destination).unwrap();
                assert_eq!(selected.sample_rate, 1000);
                assert_eq!(selected.samples, expected.samples[5..15]);
            }
        }
    }
    #[cfg(windows)]
    #[test]
    fn protected_worker_progress_is_delivered_and_cancel_kills_pipe_holding_descendants() {
        let control = std::sync::Arc::new(ProcessControl::default());
        let worker_control = control.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let worker = thread::spawn(move || {
            let mut command = hidden_command("powershell.exe");
            command.args(["-NoProfile","-Command", "Start-Process powershell.exe -WindowStyle Hidden -ArgumentList '-NoProfile','-Command','Start-Sleep -Seconds 60'; Write-Output '{\"type\":\"progress\",\"phase\":\"inference\",\"percent\":25,\"message\":\"ready\"}'; Start-Sleep -Seconds 60"]);
            run_worker(&mut command, &worker_control, |e| {
                let _ = tx.send(e);
            })
        });
        // PowerShell startup can be delayed by parallel CPU-heavy audio tests;
        // this deadline is independent of the strict cancellation deadline.
        let event = rx.recv_timeout(Duration::from_secs(60)).unwrap();
        assert_eq!(event.percent, Some(25.));
        let start = std::time::Instant::now();
        control.cancel();
        assert!(worker.join().unwrap().unwrap_err().contains("cancelled"));
        assert!(start.elapsed() < Duration::from_secs(5));
    }
}
