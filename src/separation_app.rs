use super::*;
use noctave_lab::separation::{self, Bundle, PreparedImport, ProcessControl, WorkerEvent};
use noctave_lab::ui::{UiSeparationState, UiSeparationStatus};

#[derive(Clone)]
struct JobContext {
    project: Uuid,
    clip: Option<(Uuid, Clip)>,
    project_dir: PathBuf,
    input: PathBuf,
    name: String,
    labels: Vec<String>,
    options: separation::SeparationOptions,
    start: f64,
    job_dir: PathBuf,
    project_snapshot: Project,
    source_stamp: Option<(u64, Option<std::time::SystemTime>)>,
}
enum SeparationEvent {
    Progress(Uuid, WorkerEvent),
    Finished(Uuid, Result<Bundle, String>),
    Imported(Uuid, Result<PreparedImport, String>, bool),
}
pub(super) struct SeparationRuntime {
    pub view: UiSeparationState,
    chosen_file: Option<PathBuf>,
    context: Option<JobContext>,
    result: Option<Bundle>,
    active: Option<(Uuid, Arc<ProcessControl>)>,
    receiver: Receiver<SeparationEvent>,
    sender: mpsc::Sender<SeparationEvent>,
}
impl Default for SeparationRuntime {
    fn default() -> Self {
        let (sender, receiver) = mpsc::channel();
        Self {
            view: UiSeparationState::default(),
            chosen_file: None,
            context: None,
            result: None,
            active: None,
            receiver,
            sender,
        }
    }
}
impl Drop for SeparationRuntime {
    fn drop(&mut self) {
        if let Some((_, control)) = &self.active {
            control.cancel();
        }
    }
}
impl SeparationRuntime {
    fn clear(&mut self) {
        if let Some((_, control)) = self.active.take() {
            control.cancel();
        }
        self.context = None;
        self.result = None;
        self.view = UiSeparationState::default();
        self.view.chosen_file_name = self
            .chosen_file
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|p| p.to_string_lossy().into_owned());
    }
}

fn script_root(runtime_root: &Path) -> Result<PathBuf, String> {
    let candidates = [
        runtime_root.join("scripts/separation"),
        runtime_root.join("../scripts/separation"),
    ];
    candidates
        .into_iter()
        .find(|p| p.join("engine.py").is_file() && p.join("setup.ps1").is_file())
        .ok_or_else(|| "Audio separator files are missing; restore the complete DAW package".into())
}
fn runtime_python(runtime_root: &Path) -> PathBuf {
    if let Some(path) = std::env::var_os("NOCTAVE_SEPARATOR_PYTHON") {
        return PathBuf::from(path);
    }
    #[cfg(windows)]
    let relative = "separator-runtime/venv/Scripts/python.exe";
    #[cfg(not(windows))]
    let relative = "separator-runtime/venv/bin/python";
    runtime_root.join(relative)
}
fn valid_context(context: &JobContext, project: &Project) -> bool {
    context.project == project.id
        && context.clip.as_ref().is_none_or(|(track, source)| {
            project.find_track(*track).is_some_and(|track| {
                track.clips.iter().any(|clip| {
                    clip.id == source.id
                        && serde_json::to_vec(clip).ok() == serde_json::to_vec(source).ok()
                })
            }) && project.bpm == context.project_snapshot.bpm
                && project.tempo_map == context.project_snapshot.tempo_map
                && source_stamp(source, &context.project_dir) == context.source_stamp
        })
}
fn source_stamp(clip: &Clip, directory: &Path) -> Option<(u64, Option<std::time::SystemTime>)> {
    let ClipContent::Audio { path, .. } = &clip.content else {
        return None;
    };
    std::fs::metadata(Project::resolve_audio_path(path, directory))
        .ok()
        .map(|m| (m.len(), m.modified().ok()))
}

impl App {
    pub(super) fn reset_separation(&mut self) {
        self.separation.clear();
    }
    pub(super) fn cancel_separation(&mut self) {
        if let Some((_, control)) = &self.separation.active {
            control.cancel();
            self.separation.view.status = UiSeparationStatus::Cancelling;
            self.separation.view.message =
                "Stopping; completed audio sections will be retained".into();
        }
    }
    fn separation_busy_for_edits(&self) -> bool {
        self.export_running
            || !self.takes.is_empty()
            || self.pending_recording.is_some()
            || self.audio_recording_batch.is_some()
            || self.snapshot.is_some()
            || self.engine.as_ref().is_some_and(|e| e.status().recording)
            || self.transcription.view.status.busy()
    }
    pub(super) fn choose_separation_audio(&mut self) {
        if self.separation.view.status.busy() {
            return;
        }
        if let Some(path) = self
            .file_dialog()
            .add_filter("Audio", &["wav", "mp3", "flac", "ogg", "m4a"])
            .pick_file()
        {
            self.separation.view.chosen_file_name =
                path.file_name().map(|p| p.to_string_lossy().into_owned());
            self.separation.chosen_file = Some(path);
        }
    }
    pub(super) fn start_separation(
        &mut self,
        source_clip: Option<Uuid>,
        labels: Vec<String>,
        stereo_positions: bool,
    ) {
        if self.separation.view.status.busy() || self.separation_busy_for_edits() {
            return;
        }
        let options = separation::SeparationOptions {
            stereo_positions,
            ..Default::default()
        };
        if let Err(error) = options.validate(&labels) {
            self.message = error;
            return;
        }
        let clip = source_clip.and_then(|id| {
            self.ui.project.tracks.iter().find_map(|track| {
                track
                    .clips
                    .iter()
                    .find(|clip| clip.id == id && matches!(clip.content, ClipContent::Audio { .. }))
                    .map(|clip| (track.id, clip.clone()))
            })
        });
        if source_clip.is_some() && clip.is_none() {
            self.message = "Selected source clip is unavailable".into();
            return;
        }
        let job_dir = match separation::unique_job(&self.runtime_root) {
            Ok(p) => p,
            Err(e) => {
                self.message = e;
                return;
            }
        };
        let (input, name, start) = if let Some((_, clip)) = &clip {
            (
                job_dir.join("input.wav"),
                clip.name.clone(),
                clip.start_beat,
            )
        } else if let Some(path) = &self.separation.chosen_file {
            (
                path.clone(),
                path.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                self.position(),
            )
        } else {
            self.message = "Choose an audio file or source clip".into();
            return;
        };
        self.separation.result = None;
        let source_stamp = clip
            .as_ref()
            .and_then(|(_, c)| source_stamp(c, &self.directory));
        self.separation.context = Some(JobContext {
            project: self.ui.project.id,
            clip,
            project_dir: self.directory.clone(),
            input,
            name,
            labels,
            options,
            start,
            job_dir,
            project_snapshot: self.ui.project.clone(),
            source_stamp,
        });
        self.launch_separation();
    }
    pub(super) fn resume_separation(&mut self) {
        if self.separation.view.status.busy() || self.separation_busy_for_edits() {
            return;
        }
        if self
            .separation
            .context
            .as_ref()
            .is_some_and(|c| valid_context(c, &self.ui.project))
        {
            self.launch_separation();
        } else {
            self.message = "Source or project changed; start a new separation".into();
        }
    }
    fn launch_separation(&mut self) {
        let Some(context) = self.separation.context.clone() else {
            return;
        };
        let scripts = match script_root(&self.runtime_root) {
            Ok(p) => p,
            Err(e) => {
                self.message = e;
                self.separation.view.status = UiSeparationStatus::Failed;
                self.separation.view.message = self.message.clone();
                return;
            }
        };
        let python = runtime_python(&self.runtime_root);
        let assets = std::env::var_os("NOCTAVE_SEPARATOR_ASSETS")
            .map(PathBuf::from)
            .unwrap_or_else(|| self.runtime_root.join("separator-runtime/assets"));
        let runtime = self.runtime_root.join("separator-runtime");
        let request = Uuid::new_v4();
        let control = Arc::new(ProcessControl::default());
        self.separation.active = Some((request, control.clone()));
        self.separation.view.status = UiSeparationStatus::Preparing;
        self.separation.view.source_name = Some(context.name.clone());
        self.separation.view.source_clip = context.clip.as_ref().map(|(_, c)| c.id);
        self.separation.view.phase = "Preparing separator".into();
        self.separation.view.progress = None;
        self.separation.view.message =
            "The first run prepares the local model; audio stays on this computer".into();
        self.separation.view.can_resume = false;
        self.separation.view.applied = false;
        self.separation.view.result_labels.clear();
        self.separation.view.result_pan_labels.clear();
        let tx = self.separation.sender.clone();
        std::thread::spawn(move || {
            let result = (|| {
                if !python.is_file()
                    || (std::env::var_os("NOCTAVE_SEPARATOR_PYTHON").is_none()
                        && !runtime.join("ready.json").is_file())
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
                        let _ = tx.send(SeparationEvent::Progress(request, e));
                    })?;
                }
                if let Some((_, clip)) = &context.clip
                    && !context.input.exists()
                {
                    separation::write_clip_input(
                        &context.project_snapshot,
                        clip,
                        &context.project_dir,
                        &context.input,
                        &control.cancelled,
                    )?;
                }
                let mut command = separation::hidden_command(&python);
                command
                    .arg("-u")
                    .arg(scripts.join("engine.py"))
                    .arg("--input")
                    .arg(&context.input)
                    .arg("--output")
                    .arg(context.job_dir.join("result"))
                    .arg("--assets-dir")
                    .arg(&assets)
                    .arg("--device")
                    .arg("auto")
                    .arg("--cancel-file")
                    .arg(context.job_dir.join("cancel.signal"))
                    .arg("--labels")
                    .args(&context.labels);
                context.options.append_worker_args(&mut command);
                let mut manifest = None;
                separation::run_worker(&mut command, &control, |event| {
                    if event.kind == "complete" {
                        manifest = event.manifest.clone();
                    }
                    let _ = tx.send(SeparationEvent::Progress(request, event));
                })?;
                let manifest =
                    manifest.unwrap_or_else(|| context.job_dir.join("result/manifest.json"));
                separation::validate_bundle(&manifest, &control.cancelled)
            })();
            let _ = tx.send(SeparationEvent::Finished(request, result));
        });
    }
    pub(super) fn import_separation_results(&mut self) {
        if self.separation.view.status.busy() || self.separation_busy_for_edits() {
            return;
        }
        let Some(path) = self
            .file_dialog()
            .add_filter("Noctave separation results", &["json", "zip"])
            .pick_file()
        else {
            return;
        };
        let request = Uuid::new_v4();
        let control = Arc::new(ProcessControl::default());
        self.separation.active = Some((request, control.clone()));
        self.separation.context = Some(JobContext {
            project: self.ui.project.id,
            clip: None,
            project_dir: self.directory.clone(),
            input: path.clone(),
            name: path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            labels: Vec::new(),
            options: Default::default(),
            start: self.position(),
            job_dir: path.parent().unwrap_or(Path::new(".")).to_path_buf(),
            project_snapshot: self.ui.project.clone(),
            source_stamp: None,
        });
        self.separation.view.status = UiSeparationStatus::Preparing;
        self.separation.view.progress = None;
        self.separation.view.phase = "Checking separation results".into();
        self.separation.view.source_clip = None;
        self.separation.view.can_resume = false;
        self.separation.view.applied = false;
        self.separation.result = None;
        let tx = self.separation.sender.clone();
        let import_root = self.runtime_root.clone();
        std::thread::spawn(move || {
            let result = (|| {
                let manifest = if path
                    .extension()
                    .is_some_and(|e| e.to_string_lossy().eq_ignore_ascii_case("zip"))
                {
                    let job = separation::unique_job(&import_root)?;
                    noctave_lab::separation_zip::extract_bundle(
                        &path,
                        &job.join("bundle"),
                        &control.cancelled,
                    )?
                } else {
                    path
                };
                separation::validate_bundle(&manifest, &control.cancelled)
            })();
            let _ = tx.send(SeparationEvent::Finished(request, result));
        });
    }
    pub(super) fn apply_separation_results(&mut self, mute_source: bool) {
        if self.separation.view.status.busy()
            || self.separation.view.applied
            || self.separation_busy_for_edits()
        {
            return;
        }
        let (Some(bundle), Some(context)) = (
            self.separation.result.clone(),
            self.separation.context.clone(),
        ) else {
            return;
        };
        if !valid_context(&context, &self.ui.project) {
            self.message =
                "Source changed; results remain saved, but cannot replace the current clip".into();
            return;
        }
        let request = Uuid::new_v4();
        let control = Arc::new(ProcessControl::default());
        self.separation.active = Some((request, control.clone()));
        self.separation.view.status = UiSeparationStatus::Preparing;
        self.separation.view.phase = "Adding stem tracks".into();
        self.separation.view.progress = None;
        let project = self.ui.project.clone();
        let directory = self.directory.clone();
        let tx = self.separation.sender.clone();
        std::thread::spawn(move || {
            let result = separation::prepare_import(
                &bundle,
                &project,
                &directory,
                context.start,
                &control.cancelled,
            );
            if let Err(error) = tx.send(SeparationEvent::Imported(request, result, mute_source))
                && let SeparationEvent::Imported(_, Ok(import), _) = error.0
            {
                import.cleanup();
            }
        });
    }
    pub(super) fn poll_separation(&mut self) {
        for event in self.separation.receiver.try_iter().collect::<Vec<_>>() {
            let request = match &event {
                SeparationEvent::Progress(id, _)
                | SeparationEvent::Finished(id, _)
                | SeparationEvent::Imported(id, _, _) => *id,
            };
            let valid = self
                .separation
                .active
                .as_ref()
                .is_some_and(|(id, _)| *id == request);
            if !valid {
                if let SeparationEvent::Imported(_, Ok(import), _) = event {
                    import.cleanup();
                }
                continue;
            }
            match event {
                SeparationEvent::Progress(_, event) => {
                    if self.separation.view.status == UiSeparationStatus::Cancelling {
                        continue;
                    }
                    if event.kind == "progress" {
                        self.separation.view.status = if matches!(event.phase.as_str(), "inference" | "spatial") {
                            UiSeparationStatus::Running
                        } else {
                            UiSeparationStatus::Preparing
                        };
                        self.separation.view.progress =
                            event.percent.filter(|p| p.is_finite()).map(|p| {
                                let fraction = (p / 100.0).clamp(0.0, 1.0);
                                let overall = match event.phase.as_str() {
                                    "setup" => fraction * 0.10,
                                    "assets" => 0.05 + fraction * 0.08,
                                    "decoding" => 0.13,
                                    "loading" => 0.15,
                                    "inference" => 0.15 + fraction * 0.68,
                                    "spatial" => 0.83 + fraction * 0.12,
                                    "saving" => 0.95 + fraction * 0.04,
                                    "complete" => 1.0,
                                    _ => fraction * 0.10,
                                };
                                self.separation.view.progress.unwrap_or(0.0).max(overall)
                            });
                        self.separation.view.phase = match event.phase.as_str() {
                            "setup" => "Preparing separator",
                            "assets" => "Preparing model",
                            "decoding" => "Reading audio",
                            "loading" => "Loading model",
                            "inference" => "Separating audio",
                            "spatial" => "Checking stereo positions",
                            "saving" => "Saving stems",
                            "complete" => "Checking results",
                            _ => "Preparing separator",
                        }
                        .into();
                        self.separation.view.message = event.message;
                    }
                }
                SeparationEvent::Finished(_, result) => {
                    let cancelled = self
                        .separation
                        .active
                        .as_ref()
                        .is_some_and(|(_, c)| c.cancelled.load(Ordering::Relaxed));
                    self.separation.active = None;
                    match result {
                        Ok(bundle) if !cancelled => {
                            self.separation.view.status = UiSeparationStatus::Completed;
                            self.separation.view.progress = Some(1.0);
                            self.separation.view.source_name =
                                Some(bundle.manifest.source.name.clone());
                            self.separation.view.result_labels = bundle
                                .manifest
                                .stems
                                .iter()
                                .map(|s| s.label.clone())
                                .collect();
                            self.separation.view.result_pan_labels = bundle
                                .manifest
                                .stems
                                .iter()
                                .map(|stem| match stem.pan {
                                    Some(pan) => format!("{} · pan {:+.0}%", stem.display_label(), pan * 100.0),
                                    None => stem.display_label(),
                                })
                                .collect();
                            self.separation.view.message =
                                "Stereo stems are ready; add them to the project when you choose"
                                    .into();
                            self.separation.view.phase = "Complete".into();
                            self.separation.result = Some(bundle);
                        }
                        result => {
                            self.separation.view.status = if cancelled {
                                UiSeparationStatus::Cancelled
                            } else {
                                UiSeparationStatus::Failed
                            };
                            self.separation.view.can_resume = self
                                .separation
                                .context
                                .as_ref()
                                .is_some_and(|c| !c.labels.is_empty());
                            self.separation.view.message = result
                                .err()
                                .unwrap_or_else(|| "Separation cancelled".into());
                            self.message = self.separation.view.message.clone();
                        }
                    }
                }
                SeparationEvent::Imported(_, result, mute_source) => {
                    let cancelled = self
                        .separation
                        .active
                        .as_ref()
                        .is_some_and(|(_, c)| c.cancelled.load(Ordering::Relaxed));
                    self.separation.active = None;
                    match result {
                        Ok(mut import) => {
                            let context = self.separation.context.clone();
                            if cancelled
                                || self.separation_busy_for_edits()
                                || context.as_ref().is_none_or(|c| {
                                    !valid_context(c, &self.ui.project)
                                        || c.project_dir != self.directory
                                })
                            {
                                import.cleanup();
                                self.separation.view.status = UiSeparationStatus::Completed;
                                self.separation.view.message="Project changed during import; results are retained. Add them again when ready".into();
                                continue;
                            }
                            let context = context.unwrap();
                            for track in &mut import.tracks {
                                for clip in &mut track.clips {
                                    if let ClipContent::Audio {
                                        source_duration_seconds,
                                        ..
                                    } = clip.content
                                    {
                                        clip.length_beats = self.ui.project.advance_beats(
                                            clip.start_beat,
                                            source_duration_seconds,
                                        ) - clip.start_beat;
                                    }
                                }
                            }
                            self.stop_idea_preview(true);
                            self.ui.checkpoint();
                            if mute_source
                                && let Some((track, _)) = &context.clip
                                && let Some(track) = self.ui.project.find_track_mut(*track)
                            {
                                track.muted = true;
                            }
                            let selected = import
                                .tracks
                                .get(1)
                                .and_then(|t| t.clips.first())
                                .map(|c| c.id);
                            self.ui.project.tracks.extend(import.take_tracks());
                            if let Some(clip) = selected {
                                self.ui.select_clip(clip);
                                self.ui.reveal_selected_track();
                            }
                            self.ui.project_changed();
                            self.sync_needed = true;
                            self.separation.view.status = UiSeparationStatus::Completed;
                            self.separation.view.applied = true;
                            self.separation.view.message =
                                "Stem tracks added; Undo restores the previous project".into();
                            self.message = self.separation.view.message.clone();
                        }
                        Err(error) => {
                            self.separation.view.status = UiSeparationStatus::Completed;
                            self.separation.view.message = error.clone();
                            self.message = error;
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

    fn bundle(directory: &Path) -> Bundle {
        std::fs::create_dir_all(directory).unwrap();
        let write = |name: &str, value: f32| {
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
            for _ in 0..128 {
                writer.write_sample(value).unwrap();
                writer.write_sample(-value).unwrap();
            }
            writer.finalize().unwrap();
            separation::file_hash(&path).unwrap()
        };
        let source = separation::BundleSource {
            file: "original.wav".into(),
            sha256: write("original.wav", 0.4),
            name: "Imported stereo".into(),
            original_sha256: String::new(),
        };
        let stems = vec![
            separation::BundleStem {
                label: "piano".into(),
                file: "raw-piano.wav".into(),
                sha256: write("raw-piano.wav", 0.1),
                role: "estimate".into(),
                ..Default::default()
            },
            separation::BundleStem {
                label: "residual".into(),
                file: "raw-residual.wav".into(),
                sha256: write("raw-residual.wav", 0.3),
                role: "residual".into(),
                ..Default::default()
            },
        ];
        let manifest = separation::Manifest {
            schema_version: 1,
            sample_rate: 44100,
            channels: 2,
            frames: 128,
            source,
            stems,
        };
        let path = directory.join("manifest.json");
        std::fs::write(&path, serde_json::to_vec(&manifest).unwrap()).unwrap();
        separation::validate_bundle(&path, &AtomicBool::new(false)).unwrap()
    }
    fn context(app: &App, clip: Option<(Uuid, Clip)>, result: &Bundle) -> JobContext {
        let stamp = clip
            .as_ref()
            .and_then(|(_, c)| source_stamp(c, &app.directory));
        JobContext {
            project: app.ui.project.id,
            clip,
            project_dir: app.directory.clone(),
            input: result.directory.join("original.wav"),
            name: "Fixture".into(),
            labels: vec!["piano".into()],
            options: Default::default(),
            start: 4.0,
            job_dir: result.directory.clone(),
            project_snapshot: app.ui.project.clone(),
            source_stamp: stamp,
        }
    }
    fn enqueue(app: &mut App, import: PreparedImport, mute: bool) {
        let request = Uuid::new_v4();
        app.separation.active = Some((request, Arc::new(ProcessControl::default())));
        app.separation
            .sender
            .send(SeparationEvent::Imported(request, Ok(import), mute))
            .unwrap();
    }

    #[test]
    fn async_stems_merge_with_current_edits_and_one_undo_keeps_original_midi() {
        let temp = tempfile::tempdir().unwrap();
        let result = bundle(&temp.path().join("bundle"));
        let mut app = offline_app(&temp.path().join("session"));
        let midi = app.ui.project.add_track(TrackKind::Midi);
        app.ui.project.find_track_mut(midi).unwrap().gain = 0.6;
        app.separation.context = Some(context(&app, None, &result));
        let imported = separation::prepare_import(
            &result,
            &app.ui.project,
            &app.directory,
            4.,
            &AtomicBool::new(false),
        )
        .unwrap();
        let files = imported.created_files.clone();
        // An unrelated mixer edit made while the worker copies must survive.
        app.ui.project.find_track_mut(midi).unwrap().gain = 0.25;
        let before = serde_json::to_vec(&app.ui.project).unwrap();
        enqueue(&mut app, imported, true);
        app.poll_separation();
        assert_eq!(app.ui.project.tracks.len(), 4);
        assert_eq!(app.ui.project.find_track(midi).unwrap().gain, 0.25);
        assert!(app.separation.view.applied && files.iter().all(|p| p.exists()));
        undo_project_for_test(&mut app);
        assert_eq!(serde_json::to_vec(&app.ui.project).unwrap(), before);
    }
    #[test]
    fn changed_source_cancelled_and_stale_imports_clean_only_new_files() {
        for mode in 0..3 {
            let temp = tempfile::tempdir().unwrap();
            let result = bundle(&temp.path().join("bundle"));
            let mut app = offline_app(&temp.path().join("session"));
            let id = app.ui.project.add_track(TrackKind::Audio);
            app.ui
                .project
                .import_wav(
                    result.directory.join("original.wav"),
                    id,
                    0.,
                    &app.directory,
                )
                .unwrap();
            let clip = app.ui.project.find_track(id).unwrap().clips[0].clone();
            app.separation.context = Some(context(&app, Some((id, clip)), &result));
            let imported = separation::prepare_import(
                &result,
                &app.ui.project,
                &app.directory,
                4.,
                &AtomicBool::new(false),
            )
            .unwrap();
            let files = imported.created_files.clone();
            enqueue(&mut app, imported, true);
            if mode == 0 {
                app.ui.project.find_track_mut(id).unwrap().clips[0].length_beats += 1.;
            } else if mode == 1 {
                app.separation.active.as_ref().unwrap().1.cancel();
            } else {
                app.separation.active = None;
            }
            let before = serde_json::to_vec(&app.ui.project).unwrap();
            app.poll_separation();
            assert_eq!(serde_json::to_vec(&app.ui.project).unwrap(), before);
            assert!(files.iter().all(|p| !p.exists()));
            assert!(result.directory.join("original.wav").is_file());
            assert!(!app.ui.project.find_track(id).unwrap().muted);
        }
    }
    #[test]
    fn queued_imports_are_cleaned_on_application_drop_and_changed_stems_are_rejected() {
        let temp = tempfile::tempdir().unwrap();
        let result = bundle(&temp.path().join("bundle"));
        let mut app = offline_app(&temp.path().join("session"));
        let imported = separation::prepare_import(
            &result,
            &app.ui.project,
            &app.directory,
            0.,
            &AtomicBool::new(false),
        )
        .unwrap();
        let files = imported.created_files.clone();
        enqueue(&mut app, imported, false);
        drop(app);
        assert!(files.iter().all(|p| !p.exists()));
        let changed = result.directory.join("raw-piano.wav");
        std::fs::copy(result.directory.join("raw-residual.wav"), changed).unwrap();
        let directory = temp.path().join("another-session");
        assert!(
            separation::prepare_import(
                &result,
                &Project::new(),
                &directory,
                0.,
                &AtomicBool::new(false)
            )
            .unwrap_err()
            .contains("changed")
        );
        assert_eq!(
            std::fs::read_dir(directory.join("assets/audio"))
                .unwrap()
                .count(),
            0
        );
    }
    #[test]
    fn active_progress_is_monotonic_and_new_project_discards_previous_completion() {
        let temp = tempfile::tempdir().unwrap();
        let mut app = offline_app(temp.path());
        let request = Uuid::new_v4();
        app.separation.active = Some((request, Arc::new(ProcessControl::default())));
        let mut last = 0.;
        for (phase, percent) in [
            ("setup", 100.),
            ("assets", 10.),
            ("assets", 100.),
            ("decoding", 0.),
            ("loading", 0.),
            ("inference", 5.),
            ("inference", 80.),
            ("spatial", 10.),
            ("spatial", 100.),
            ("saving", 25.),
        ] {
            app.separation
                .sender
                .send(SeparationEvent::Progress(
                    request,
                    WorkerEvent {
                        kind: "progress".into(),
                        phase: phase.into(),
                        percent: Some(percent),
                        message: String::new(),
                        manifest: None,
                    },
                ))
                .unwrap();
            app.poll_separation();
            let value = app.separation.view.progress.unwrap();
            assert!(value >= last && value <= 1.);
            last = value;
        }
        app.reset_separation();
        app.separation
            .sender
            .send(SeparationEvent::Finished(
                request,
                Err("Late old result".into()),
            ))
            .unwrap();
        app.poll_separation();
        assert_eq!(app.separation.view.status, UiSeparationStatus::Idle);
        assert!(app.separation.result.is_none());
    }
    #[test]
    #[ignore = "Requires NOCTAVE_SEPARATOR_PYTHON, NOCTAVE_SEPARATOR_ASSETS and DAW_TEST_SEPARATION_SOURCE; local model runs on CPU"]
    fn actual_separator_runs_through_app_worker_and_imports_in_one_undo() {
        let source = PathBuf::from(
            std::env::var_os("DAW_TEST_SEPARATION_SOURCE").expect("Set test audio path"),
        );
        let temp = tempfile::tempdir().unwrap();
        let mut app = offline_app(temp.path());
        app.separation.chosen_file = Some(source.clone());
        let original = std::fs::read(source).unwrap();
        let before = serde_json::to_vec(&app.ui.project).unwrap();
        app.start_separation(
            None,
            separation::LABELS.iter().map(|s| s.to_string()).collect(),
            false,
        );
        let started = Instant::now();
        let mut saw_progress = false;
        while app.separation.active.is_some() && started.elapsed() < Duration::from_secs(240) {
            app.poll_separation();
            saw_progress |= app
                .separation
                .view
                .progress
                .is_some_and(|p| p > 0.15 && p < 1.0);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(
            app.separation.view.status,
            UiSeparationStatus::Completed,
            "{}",
            app.separation.view.message
        );
        assert!(saw_progress);
        app.apply_separation_results(false);
        let import_started = Instant::now();
        while app.separation.active.is_some() && import_started.elapsed() < Duration::from_secs(10)
        {
            app.poll_separation();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(
            app.separation.view.applied,
            "{}",
            app.separation.view.message
        );
        assert_eq!(app.ui.project.tracks.len(), 6);
        assert_eq!(
            std::fs::read(app.separation.context.as_ref().unwrap().input.clone()).unwrap(),
            original
        );
        undo_project_for_test(&mut app);
        assert_eq!(serde_json::to_vec(&app.ui.project).unwrap(), before);
    }
}
