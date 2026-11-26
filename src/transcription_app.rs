use super::*;
use noctave_lab::separation::{self, ProcessControl, WorkerEvent};
use noctave_lab::transcription::{self, Transcript};
use noctave_lab::ui::{UiTranscriptionState, UiTranscriptionStatus};
use std::io::{Read, Write};

#[derive(Clone)]
struct Context {
    project: Uuid,
    clip: Option<(Uuid, Clip)>,
    source: PathBuf,
    source_stamp: Option<(u64, Option<std::time::SystemTime>)>,
    directory: PathBuf,
    snapshot: Project,
    input: PathBuf,
    job: PathBuf,
    role: String,
    name: String,
    start: f64,
}
enum Event {
    Progress(Uuid, WorkerEvent),
    Finished(Uuid, Result<Transcript, String>),
}
pub(super) struct TranscriptionRuntime {
    pub view: UiTranscriptionState,
    chosen_file: Option<PathBuf>,
    context: Option<Context>,
    result: Option<Transcript>,
    active: Option<(Uuid, Arc<ProcessControl>)>,
    sender: mpsc::Sender<Event>,
    receiver: Receiver<Event>,
}
impl Default for TranscriptionRuntime {
    fn default() -> Self {
        let (sender, receiver) = mpsc::channel();
        Self {
            view: Default::default(),
            chosen_file: None,
            context: None,
            result: None,
            active: None,
            sender,
            receiver,
        }
    }
}
impl Drop for TranscriptionRuntime {
    fn drop(&mut self) {
        if let Some((_, control)) = &self.active {
            control.cancel();
        }
    }
}
fn stamp(path: &Path) -> Option<(u64, Option<std::time::SystemTime>)> {
    std::fs::metadata(path)
        .ok()
        .map(|m| (m.len(), m.modified().ok()))
}
fn valid(context: &Context, project: &Project, directory: &Path) -> bool {
    context.project == project.id
        && context.directory == directory
        && context.snapshot.bpm == project.bpm
        && context.snapshot.tempo_map == project.tempo_map
        && stamp(&context.source) == context.source_stamp
        && context.clip.as_ref().is_none_or(|(track, source)| {
            project.find_track(*track).is_some_and(|t| {
                t.clips.iter().any(|c| {
                    c.id == source.id
                        && serde_json::to_vec(c).ok() == serde_json::to_vec(source).ok()
                })
            })
        })
}
fn scripts(root: &Path) -> Result<PathBuf, String> {
    [
        root.join("scripts/transcription"),
        root.join("../scripts/transcription"),
    ]
    .into_iter()
    .find(|p| p.join("engine.py").is_file() && p.join("setup.ps1").is_file())
    .ok_or_else(|| "MIDI converter files are missing; restore the complete DAW package".into())
}
fn python(root: &Path) -> PathBuf {
    std::env::var_os("NOCTAVE_TRANSCRIPTION_PYTHON")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            #[cfg(windows)]
            let relative = "separator-runtime/venv/Scripts/python.exe";
            #[cfg(not(windows))]
            let relative = "separator-runtime/venv/bin/python";
            root.join(relative)
        })
}
fn copy_snapshot(context: &Context, cancelled: &AtomicBool) -> Result<(), String> {
    if context.input.exists() {
        return Ok(());
    }
    if context
        .source_stamp
        .is_none_or(|(size, _)| size > 4 * 1024 * 1024 * 1024)
    {
        return Err("Choose an audio file smaller than 4 GB".into());
    }
    let mut input = std::fs::File::open(&context.source).map_err(|e| e.to_string())?;
    let mut output = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&context.input)
        .map_err(|e| e.to_string())?;
    let result = (|| {
        let mut buffer = [0_u8; 65536];
        let mut count = 0_u64;
        loop {
            if cancelled.load(Ordering::Relaxed) {
                return Err("MIDI conversion cancelled".into());
            }
            let read = input.read(&mut buffer).map_err(|e| e.to_string())?;
            if read == 0 {
                break;
            }
            count += read as u64;
            if count > 4 * 1024 * 1024 * 1024 {
                return Err("Audio source exceeds the supported size".into());
            }
            output
                .write_all(&buffer[..read])
                .map_err(|e| e.to_string())?;
        }
        output.sync_all().map_err(|e| e.to_string())?;
        if stamp(&context.source) != context.source_stamp
            || context.source_stamp.is_none_or(|(size, _)| size != count)
        {
            return Err("Audio source changed while preparing the conversion".into());
        }
        Ok(())
    })();
    drop(output);
    if result.is_err() {
        let _ = std::fs::remove_file(&context.input);
    }
    result
}
fn overall(event: &WorkerEvent, previous: Option<f32>) -> Option<f32> {
    event.percent.filter(|p| p.is_finite()).map(|p| {
        let fraction = (p / 100.0).clamp(0.0, 1.0);
        let value = match event.phase.as_str() {
            "setup" => fraction * 0.10,
            "assets" => 0.05 + fraction * 0.08,
            "decoding" => 0.13,
            "loading" => 0.15,
            "inference" => 0.15 + fraction * 0.73,
            "analysis" => 0.88 + fraction * 0.09,
            "saving" => 0.97 + fraction * 0.02,
            "complete" => 1.0,
            _ => fraction * 0.10,
        };
        previous.unwrap_or(0.0).max(value)
    })
}

impl App {
    pub(super) fn reset_transcription(&mut self) {
        self.cancel_transcription();
        self.transcription.context = None;
        self.transcription.result = None;
        self.transcription.active = None;
        self.transcription.view = Default::default();
        self.transcription.view.chosen_file_name = self
            .transcription
            .chosen_file
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|p| p.to_string_lossy().into_owned());
    }
    pub(super) fn cancel_transcription(&mut self) {
        if let Some((_, control)) = &self.transcription.active {
            control.cancel();
            self.transcription.view.status = UiTranscriptionStatus::Cancelling;
            self.transcription.view.message =
                "Stopping MIDI conversion; existing tracks stay unchanged".into();
        }
    }
    fn transcription_locked(&self) -> bool {
        self.export_running
            || !self.takes.is_empty()
            || self.pending_recording.is_some()
            || self.audio_recording_batch.is_some()
            || self.snapshot.is_some()
            || self.engine.as_ref().is_some_and(|e| e.status().recording)
            || self.separation.view.status.busy()
    }
    pub(super) fn choose_transcription_audio(&mut self) {
        if self.transcription.view.status.busy() {
            return;
        }
        if let Some(path) = self
            .file_dialog()
            .add_filter("Audio", &["wav", "mp3", "flac", "ogg", "m4a"])
            .pick_file()
        {
            self.transcription.view.chosen_file_name =
                path.file_name().map(|p| p.to_string_lossy().into_owned());
            self.transcription.chosen_file = Some(path);
        }
    }
    pub(super) fn start_transcription(&mut self, source_clip: Option<Uuid>, role: String) {
        if self.transcription.view.status.busy() || self.transcription_locked() {
            return;
        }
        if !transcription::ROLES.contains(&role.as_str()) {
            self.message = "Choose a supported instrument profile".into();
            return;
        }
        let clip = source_clip.and_then(|id| {
            self.ui.project.tracks.iter().find_map(|t| {
                t.clips
                    .iter()
                    .find(|c| c.id == id && matches!(c.content, ClipContent::Audio { .. }))
                    .map(|c| (t.id, c.clone()))
            })
        });
        if source_clip.is_some() && clip.is_none() {
            self.message = "Selected audio clip is unavailable".into();
            return;
        }
        let root = self.runtime_root.join("transcription-jobs");
        let job = root.join(Uuid::new_v4().to_string());
        if let Err(e) = std::fs::create_dir_all(&root).and_then(|_| std::fs::create_dir(&job)) {
            self.message = format!("Cannot create MIDI conversion job: {e}");
            return;
        }
        let (source, name, start, extension) = if let Some((_, c)) = &clip {
            let ClipContent::Audio { path, .. } = &c.content else {
                return;
            };
            (
                Project::resolve_audio_path(path, &self.directory),
                c.name.clone(),
                c.start_beat,
                "wav".to_string(),
            )
        } else if let Some(path) = &self.transcription.chosen_file {
            let extension = path
                .extension()
                .map(|v| v.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            if !["wav", "mp3", "flac", "ogg", "m4a"].contains(&extension.as_str()) {
                self.message = "Choose a supported audio format".into();
                return;
            }
            (
                path.clone(),
                path.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                0.0,
                extension,
            )
        } else {
            self.message = "Choose an audio file or source clip".into();
            return;
        };
        let source_stamp = stamp(&source);
        if source_stamp.is_none() {
            self.message = "Audio source is unavailable".into();
            return;
        }
        self.transcription.result = None;
        self.transcription.context = Some(Context {
            project: self.ui.project.id,
            clip,
            source,
            source_stamp,
            directory: self.directory.clone(),
            snapshot: self.ui.project.clone(),
            input: job.join(format!("input.{extension}")),
            job,
            role,
            name,
            start,
        });
        self.launch_transcription();
    }
    pub(super) fn resume_transcription(&mut self) {
        if self.transcription.view.status.busy() || self.transcription_locked() {
            return;
        }
        if self
            .transcription
            .context
            .as_ref()
            .is_some_and(|c| valid(c, &self.ui.project, &self.directory))
        {
            self.launch_transcription();
        } else {
            self.message = "Source or project changed; start a new MIDI conversion".into();
        }
    }
    fn launch_transcription(&mut self) {
        let Some(context) = self.transcription.context.clone() else {
            return;
        };
        let scripts = match scripts(&self.runtime_root) {
            Ok(p) => p,
            Err(e) => {
                self.transcription.view.status = UiTranscriptionStatus::Failed;
                self.transcription.view.message = e.clone();
                self.message = e;
                return;
            }
        };
        let python = python(&self.runtime_root);
        let runtime = self.runtime_root.join("separator-runtime");
        let assets = std::env::var_os("NOCTAVE_TRANSCRIPTION_ASSETS")
            .map(PathBuf::from)
            .unwrap_or_else(|| runtime.join("transcription-assets"));
        let request = Uuid::new_v4();
        let control = Arc::new(ProcessControl::default());
        self.transcription.active = Some((request, control.clone()));
        self.transcription.view.status = UiTranscriptionStatus::Preparing;
        self.transcription.view.source_name = Some(context.name.clone());
        self.transcription.view.phase = "Preparing MIDI converter".into();
        self.transcription.view.message = "Processing the source audio in the background".into();
        self.transcription.view.progress = None;
        self.transcription.view.can_resume = false;
        self.transcription.view.applied = false;
        self.transcription.view.note_count = 0;
        self.transcription.view.pitch_range = None;
        self.transcription.view.warnings.clear();
        let tx = self.transcription.sender.clone();
        std::thread::spawn(move || {
            let result = (|| {
                if !python.is_file()
                    || (std::env::var_os("NOCTAVE_TRANSCRIPTION_PYTHON").is_none()
                        && !runtime.join("transcription-ready.json").is_file())
                {
                    #[cfg(windows)]
                    let mut setup = separation::hidden_command("powershell.exe");
                    #[cfg(windows)]
                    setup
                        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
                        .arg(scripts.join("setup.ps1"))
                        .arg("-RuntimeDir")
                        .arg(&runtime);
                    #[cfg(not(windows))]
                    let mut setup = separation::hidden_command("python3");
                    #[cfg(not(windows))]
                    setup
                        .arg(scripts.join("setup.py"))
                        .arg("--runtime-dir")
                        .arg(&runtime);
                    separation::run_worker(&mut setup, &control, |e| {
                        let _ = tx.send(Event::Progress(request, e));
                    })?;
                }
                if let Some((_, clip)) = &context.clip {
                    if !context.input.exists() {
                        separation::write_clip_input(
                            &context.snapshot,
                            clip,
                            &context.directory,
                            &context.input,
                            &control.cancelled,
                        )?;
                    }
                } else {
                    copy_snapshot(&context, &control.cancelled)?;
                }
                let mut command = separation::hidden_command(&python);
                command
                    .arg("-u")
                    .arg(scripts.join("engine.py"))
                    .arg("--input")
                    .arg(&context.input)
                    .arg("--output")
                    .arg(context.job.join("result"))
                    .arg("--assets-dir")
                    .arg(&assets)
                    .arg("--role")
                    .arg(&context.role)
                    .arg("--device")
                    .arg("auto")
                    .arg("--cancel-file")
                    .arg(context.job.join("cancel.signal"));
                let mut manifest = None;
                separation::run_worker(&mut command, &control, |event| {
                    if event.kind == "complete" {
                        manifest = event.manifest.clone();
                    }
                    let _ = tx.send(Event::Progress(request, event));
                })?;
                let manifest = manifest.ok_or("MIDI converter did not publish a result")?;
                let result_root = context
                    .job
                    .join("result")
                    .canonicalize()
                    .map_err(|e| e.to_string())?;
                let manifest = manifest.canonicalize().map_err(|e| e.to_string())?;
                if !manifest.starts_with(result_root) {
                    return Err("MIDI result escaped its job directory".into());
                }
                transcription::validate_transcript(
                    &manifest,
                    &context.input,
                    &context.role,
                    &control.cancelled,
                )
            })();
            let _ = tx.send(Event::Finished(request, result));
        });
    }
    pub(super) fn apply_transcription(&mut self) {
        if self.transcription.view.status != UiTranscriptionStatus::Completed
            || self.transcription.view.applied
            || self.transcription_locked()
        {
            return;
        }
        let (Some(context), Some(result)) = (
            self.transcription.context.clone(),
            self.transcription.result.clone(),
        ) else {
            return;
        };
        if !valid(&context, &self.ui.project, &self.directory) {
            self.message = "Audio source or tempo changed; start a new MIDI conversion".into();
            return;
        }
        if result.notes.is_empty() {
            self.message = "No pitched notes were detected".into();
            return;
        }
        let track = match transcription::midi_track(
            &result,
            &self.ui.project,
            context.start,
            &context.name,
            context.clip.as_ref().map(|(_, c)| c.id),
        ) {
            Ok(t) => t,
            Err(e) => {
                self.message = e;
                return;
            }
        };
        let clip = track.clips[0].id;
        let mut candidate = self.ui.project.clone();
        candidate.tracks.push(track.clone());
        if let Err(e) = candidate.validate() {
            self.message = e;
            return;
        }
        self.stop_idea_preview(true);
        self.ui.checkpoint();
        self.ui.project.tracks.push(track);
        self.ui.select_clip(clip);
        self.ui.reveal_selected_track();
        self.ui.project_changed();
        self.sync_needed = true;
        self.transcription.view.applied = true;
        self.transcription.view.message =
            "Added editable MIDI with measured timing; Undo restores the project".into();
        self.message = self.transcription.view.message.clone();
    }
    pub(super) fn poll_transcription(&mut self) {
        for event in self.transcription.receiver.try_iter().collect::<Vec<_>>() {
            let request = match &event {
                Event::Progress(id, _) | Event::Finished(id, _) => *id,
            };
            if !self
                .transcription
                .active
                .as_ref()
                .is_some_and(|(id, _)| *id == request)
            {
                continue;
            }
            match event {
                Event::Progress(_, event) => {
                    if self.transcription.view.status == UiTranscriptionStatus::Cancelling
                        || event.kind != "progress"
                    {
                        continue;
                    }
                    self.transcription.view.status =
                        if ["inference", "analysis"].contains(&event.phase.as_str()) {
                            UiTranscriptionStatus::Running
                        } else {
                            UiTranscriptionStatus::Preparing
                        };
                    self.transcription.view.progress =
                        overall(&event, self.transcription.view.progress)
                            .or(self.transcription.view.progress);
                    self.transcription.view.phase = match event.phase.as_str() {
                        "setup" => "Preparing MIDI converter",
                        "assets" => "Preparing model",
                        "decoding" => "Reading audio",
                        "loading" => "Loading transcription model",
                        "inference" => "Detecting notes",
                        "analysis" => "Refining note attacks and releases",
                        "saving" => "Saving MIDI result",
                        "complete" => "Checking MIDI result",
                        _ => "Preparing MIDI converter",
                    }
                    .into();
                    self.transcription.view.message = event.message;
                }
                Event::Finished(_, result) => {
                    let cancelled = self
                        .transcription
                        .active
                        .as_ref()
                        .is_some_and(|(_, c)| c.cancelled.load(Ordering::Relaxed));
                    self.transcription.active = None;
                    match result {
                        Ok(result) if !cancelled => {
                            self.transcription.view.status = UiTranscriptionStatus::Completed;
                            self.transcription.view.progress = Some(1.0);
                            self.transcription.view.note_count = result.notes.len();
                            self.transcription.view.pitch_range = result
                                .notes
                                .iter()
                                .map(|n| n.pitch)
                                .min()
                                .zip(result.notes.iter().map(|n| n.pitch).max());
                            self.transcription.view.warnings = result.warnings.clone();
                            self.transcription.view.phase = "MIDI ready".into();
                            self.transcription.view.message =
                                "Review the result, then add an editable MIDI track".into();
                            self.transcription.result = Some(result);
                        }
                        result => {
                            self.transcription.view.status = if cancelled {
                                UiTranscriptionStatus::Cancelled
                            } else {
                                UiTranscriptionStatus::Failed
                            };
                            self.transcription.view.can_resume =
                                self.transcription.context.is_some();
                            self.transcription.view.message = result
                                .err()
                                .unwrap_or_else(|| "MIDI conversion cancelled".into());
                            self.message = self.transcription.view.message.clone();
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{offline_app, undo_project_for_test};
    fn setup(app: &mut App) -> Transcript {
        let path = app.directory.join("source.wav");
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
        for _ in 0..88200 {
            writer.write_sample(0.0_f32).unwrap();
        }
        writer.finalize().unwrap();
        let track = app.ui.project.add_track(TrackKind::Audio);
        let clip = Clip {
            id: Uuid::new_v4(),
            name: "Source".into(),
            start_beat: 8.0,
            length_beats: 2.0,
            source_offset_beats: 0.0,
            locked: false,
            source_clip: None,
            audio_edit: Default::default(),
            warp_source: None,
            midi_controls: Vec::new(),
            content: ClipContent::Audio {
                path: path.to_string_lossy().into_owned(),
                peaks: vec![],
                source_duration_seconds: 1.0,
            },
        };
        app.ui
            .project
            .find_track_mut(track)
            .unwrap()
            .clips
            .push(clip.clone());
        app.transcription.context = Some(Context {
            project: app.ui.project.id,
            clip: Some((track, clip)),
            source: path.clone(),
            source_stamp: stamp(&path),
            directory: app.directory.clone(),
            snapshot: app.ui.project.clone(),
            input: path,
            job: app.directory.clone(),
            role: "piano".into(),
            name: "Source".into(),
            start: 8.0,
        });
        serde_json::from_value(serde_json::json!({"schema_version":1,"engine_version":"1.0.0","role":"piano","duration_seconds":1.0,
            "source":{"sha256":"0".repeat(64),"file_name":"source.wav"},"notes":[
            {"start_seconds":0.0,"duration_seconds":0.5,"pitch":36,"velocity":0.6,"confidence":0.9},
            {"start_seconds":0.0,"duration_seconds":0.2,"pitch":72,"velocity":0.5,"confidence":0.8},
            {"start_seconds":0.3,"duration_seconds":0.2,"pitch":72,"velocity":0.5,"confidence":0.8}]})).unwrap()
    }
    #[test]
    fn polyphonic_apply_preserves_current_edits_and_has_one_undo() {
        let temp = tempfile::tempdir().unwrap();
        let mut app = offline_app(temp.path());
        let transcript = setup(&mut app);
        app.transcription.result = Some(transcript);
        app.transcription.view.status = UiTranscriptionStatus::Completed;
        let independent = app.ui.project.add_track(TrackKind::Midi);
        app.ui
            .project
            .find_track_mut(independent)
            .unwrap()
            .clips
            .push(Clip::midi("Independent", 0.0, 2.0, vec![]));
        let before = serde_json::to_value(&app.ui.project).unwrap();
        app.apply_transcription();
        assert!(app.transcription.view.applied);
        assert_eq!(app.ui.project.tracks.len(), 3);
        assert_eq!(app.ui.project.tracks[2].clips[0].effective_notes().len(), 3);
        app.apply_transcription();
        assert_eq!(app.ui.project.tracks.len(), 3);
        undo_project_for_test(&mut app);
        assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), before);
    }
    #[test]
    fn stale_source_tempo_and_cancelled_request_cannot_apply() {
        let temp = tempfile::tempdir().unwrap();
        let mut app = offline_app(temp.path());
        let transcript = setup(&mut app);
        app.transcription.result = Some(transcript.clone());
        app.transcription.view.status = UiTranscriptionStatus::Completed;
        app.ui.project.bpm += 10.0;
        app.apply_transcription();
        assert!(!app.transcription.view.applied);
        app.ui.project.bpm -= 10.0;
        let old = Uuid::new_v4();
        let current = Uuid::new_v4();
        let control = Arc::new(ProcessControl::default());
        app.transcription.active = Some((current, control.clone()));
        app.transcription
            .sender
            .send(Event::Finished(old, Ok(transcript.clone())))
            .unwrap();
        app.poll_transcription();
        assert!(app.transcription.active.is_some());
        app.cancel_transcription();
        app.transcription
            .sender
            .send(Event::Finished(current, Ok(transcript)))
            .unwrap();
        app.poll_transcription();
        assert_eq!(
            app.transcription.view.status,
            UiTranscriptionStatus::Cancelled
        );
        app.reset_transcription();
        assert!(app.transcription.result.is_none());
    }
    #[test]
    fn progress_is_finite_bounded_and_monotonic() {
        let mut event = WorkerEvent {
            kind: "progress".into(),
            phase: "inference".into(),
            percent: Some(150.0),
            message: String::new(),
            manifest: None,
        };
        let first = overall(&event, None).unwrap();
        assert!((0.0..=1.0).contains(&first));
        event.phase = "setup".into();
        event.percent = Some(-10.0);
        assert_eq!(overall(&event, Some(first)), Some(first));
        event.percent = Some(f32::NAN);
        assert_eq!(overall(&event, Some(first)), None);
    }

    #[test]
    fn cancelled_source_copy_removes_only_its_owned_snapshot() {
        let temp = tempfile::tempdir().unwrap();
        let mut app = offline_app(temp.path());
        setup(&mut app);
        let mut context = app.transcription.context.clone().unwrap();
        context.input = temp.path().join("owned-input.wav");
        let original = std::fs::read(&context.source).unwrap();
        assert!(copy_snapshot(&context, &AtomicBool::new(true)).is_err());
        assert!(!context.input.exists());
        assert_eq!(std::fs::read(&context.source).unwrap(), original);
        copy_snapshot(&context, &AtomicBool::new(false)).unwrap();
        assert_eq!(std::fs::read(&context.input).unwrap(), original);
        std::fs::write(&context.source, b"changed").unwrap();
        assert!(!valid(&context, &app.ui.project, &app.directory));
    }

    #[test]
    fn dropping_runtime_cancels_its_owned_worker() {
        let control = Arc::new(ProcessControl::default());
        let mut runtime = TranscriptionRuntime::default();
        runtime.active = Some((Uuid::new_v4(), control.clone()));
        drop(runtime);
        assert!(control.cancelled.load(Ordering::Relaxed));
    }

    #[test]
    #[ignore = "Requires NOCTAVE_TRANSCRIPTION_PYTHON, NOCTAVE_TRANSCRIPTION_ASSETS and DAW_TEST_TRANSCRIPTION_SOURCE; runs an actual local model"]
    fn actual_transcription_runs_through_app_worker_and_imports_in_one_undo() {
        let source = PathBuf::from(
            std::env::var_os("DAW_TEST_TRANSCRIPTION_SOURCE").expect("Set test audio path"),
        );
        let role = std::env::var("DAW_TEST_TRANSCRIPTION_ROLE").unwrap_or_else(|_| "piano".into());
        let original = std::fs::read(&source).unwrap();
        let temp = tempfile::tempdir().unwrap();
        let mut app = offline_app(temp.path());
        app.transcription.chosen_file = Some(source.clone());
        let before = serde_json::to_vec(&app.ui.project).unwrap();
        app.start_transcription(None, role);
        let started = Instant::now();
        let mut saw_progress = false;
        while app.transcription.active.is_some() && started.elapsed() < Duration::from_secs(600) {
            app.poll_transcription();
            saw_progress |= app
                .transcription
                .view
                .progress
                .is_some_and(|p| p > 0.15 && p < 1.0);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(
            app.transcription.view.status,
            UiTranscriptionStatus::Completed,
            "{}",
            app.transcription.view.message
        );
        assert!(saw_progress);
        assert!(
            app.transcription.view.note_count > 0,
            "Choose a source containing pitched notes"
        );
        app.apply_transcription();
        assert!(app.transcription.view.applied, "{}", app.message);
        assert_eq!(app.ui.project.tracks.len(), 1);
        assert_eq!(std::fs::read(source).unwrap(), original);
        assert_eq!(
            std::fs::read(&app.transcription.context.as_ref().unwrap().input).unwrap(),
            original
        );
        undo_project_for_test(&mut app);
        assert_eq!(serde_json::to_vec(&app.ui.project).unwrap(), before);
    }
}
