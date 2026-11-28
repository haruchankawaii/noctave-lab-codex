//! The editor owns the final filename. A crash in a third-party render call
//! can only leave unpublished files inside a directory created for that job.
use crate::{
    export::{self, ExportKind, ExportOptions, ExportPhase, ExportReport},
    model::Project,
};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{BufReader, BufWriter, Write},
    path::{Component, Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use uuid::Uuid;

#[derive(Serialize, Deserialize)]
struct Request {
    project: Project,
    directory: PathBuf,
    kind: ExportKind,
    options: ExportOptions,
    #[serde(default)]
    float_mix: bool,
    #[serde(default)]
    freeze_cache_budget: Option<u64>,
}

impl Request {
    fn output(&self, stage: &Path) -> PathBuf {
        if self.kind == ExportKind::Mix {
            stage.join(format!("audio.{}", self.options.format.extension()))
        } else {
            stage.join("bundle")
        }
    }
}

struct Stage(PathBuf);

impl Drop for Stage {
    fn drop(&mut self) {
        // This is a newly created sibling of the destination, never the destination itself.
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct OwnedChild(Child);

impl Drop for OwnedChild {
    fn drop(&mut self) {
        if self.0.try_wait().ok().flatten().is_none() {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

pub fn export_in_process_worker(
    project: Project,
    directory: &Path,
    destination: &Path,
    kind: ExportKind,
    options: ExportOptions,
    cancelled: &AtomicBool,
    progress: impl FnMut(ExportPhase),
) -> Result<ExportReport, String> {
    start_worker(Request { project, directory: absolute(directory)?, kind, options, float_mix: false, freeze_cache_budget: None },
        destination, cancelled, progress)
}

pub fn bounce_in_process_worker(
    project: Project, directory: &Path, destination: &Path, options: ExportOptions,
    cancelled: &AtomicBool, progress: impl FnMut(ExportPhase),
) -> Result<ExportReport, String> {
    start_worker(Request { project, directory: absolute(directory)?, kind: ExportKind::Mix, options, float_mix: true, freeze_cache_budget: None },
        destination, cancelled, progress)
}

pub fn freeze_instrument_outputs_in_worker(
    project: Project, directory: &Path, destination: &Path, rate: u32,
    budget: u64, cancelled: &AtomicBool,
) -> Result<(), String> {
    let request = Request {
        project, directory: absolute(directory)?, kind: ExportKind::Mix,
        options: ExportOptions { sample_rate: rate, ..Default::default() },
        float_mix: false, freeze_cache_budget: Some(budget),
    };
    start_worker(request, destination, cancelled, |_| {}).map(|_| ())
}

fn start_worker(
    request: Request, destination: &Path, cancelled: &AtomicBool, progress: impl FnMut(ExportPhase),
) -> Result<ExportReport, String> {
    let executable = std::env::current_exe()
        .map_err(|error| format!("Cannot locate the render executable: {error}"))?;
    let mut command = Command::new(executable);
    command.arg("--export-worker");
    run_worker(
        request,
        &absolute(destination)?,
        cancelled,
        progress,
        command,
    )
}

fn absolute(path: &Path) -> Result<PathBuf, String> {
    if path.is_absolute() {
        Ok(path.to_owned())
    } else {
        Ok(std::env::current_dir()
            .map_err(|error| error.to_string())?
            .join(path))
    }
}

fn run_worker(
    request: Request,
    destination: &Path,
    cancelled: &AtomicBool,
    mut progress: impl FnMut(ExportPhase),
    mut command: Command,
) -> Result<ExportReport, String> {
    check_cancel(cancelled)?;
    let parent = destination
        .parent()
        .filter(|path| path.is_dir())
        .ok_or("Choose an existing export folder")?;
    let parent = parent
        .canonicalize()
        .map_err(|error| format!("Cannot resolve export folder: {error}"))?;
    let destination = parent.join(destination.file_name().ok_or("Choose an export filename")?);
    validate_destination(&request, &destination)?;
    let stage = parent.join(format!(".noctave-render-{}", Uuid::new_v4()));
    fs::create_dir(&stage).map_err(|error| format!("Cannot stage export: {error}"))?;
    let stage = Stage(stage);
    let description = stage.0.join("request.json");
    let payload = request.output(&stage.0);
    write_json(&description, &request)?;
    check_cancel(cancelled)?;
    command
        .arg(&stage.0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let mut child = OwnedChild(
        command
            .spawn()
            .map_err(|error| format!("Cannot start render worker: {error}"))?,
    );
    #[cfg(windows)]
    let _lifetime = crate::separation::ProcessJob::attach_running(&child.0).ok();
    let mut phase = ExportPhase::Rendering;
    progress(phase);
    let phase_path = stage.0.join("progress.json");
    let status = loop {
        check_cancel(cancelled)?;
        if let Ok(next) = read_json::<ExportPhase>(&phase_path)
            && phase != next
        {
            phase = next;
            progress(phase);
        }
        match child
            .0
            .try_wait()
            .map_err(|error| format!("Cannot check render worker: {error}"))?
        {
            Some(status) => break status,
            None => std::thread::sleep(Duration::from_millis(40)),
        }
    };
    check_cancel(cancelled)?;
    if !status.success() {
        return Err(format!(
            "Render worker stopped during {} ({status}). Check the active VST3 plug-ins.",
            phase.label().trim_end_matches('…').to_lowercase()
        ));
    }
    let mut report = read_json::<Result<ExportReport, String>>(&stage.0.join("result.json"))?
        .map_err(|error| format!("Export failed: {error}"))?;
    if report.destination != payload || report.files.is_empty() {
        return Err("Render worker returned an incomplete result".into());
    }
    for file in &mut report.files {
        if !file.path.is_file() {
            return Err("Render worker did not produce every expected file".into());
        }
        if request.kind == ExportKind::Mix && file.path == payload {
            file.path = destination.clone();
        } else if request.kind != ExportKind::Mix {
            let relative = file
                .path
                .strip_prefix(&payload)
                .map_err(|_| "Invalid rendered bundle path")?;
            if !relative
                .components()
                .all(|part| matches!(part, Component::Normal(_)))
            {
                return Err("Invalid rendered bundle path".into());
            }
            file.path = destination.join(relative);
        } else {
            return Err("Invalid rendered mix path".into());
        }
    }
    progress(ExportPhase::Publishing);
    check_cancel(cancelled)?;
    validate_destination(&request, &destination)?;
    fs::rename(&payload, &destination)
        .map_err(|error| format!("Cannot publish export: {error}"))?;
    report.destination = destination;
    Ok(report)
}

fn validate_destination(request: &Request, destination: &Path) -> Result<(), String> {
    if request.kind == ExportKind::Mix {
        crate::audio::protect_render_destination(
            &request.project,
            &request.directory,
            destination,
        )?;
        if destination.is_dir() {
            return Err("Choose a file for the mix".into());
        }
    } else if destination.exists() {
        return Err("Choose a new folder for the export bundle".into());
    }
    Ok(())
}

fn check_cancel(cancelled: &AtomicBool) -> Result<(), String> {
    if cancelled.load(Ordering::Acquire) {
        Err("Export cancelled".into())
    } else {
        Ok(())
    }
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, String> {
    let file =
        File::open(path).map_err(|error| format!("Cannot read render worker file: {error}"))?;
    serde_json::from_reader(BufReader::new(file))
        .map_err(|error| format!("Invalid render worker response: {error}"))
}

fn write_json(path: &Path, data: &impl Serialize) -> Result<(), String> {
    let file =
        File::create(path).map_err(|error| format!("Cannot create render worker file: {error}"))?;
    let mut file = BufWriter::new(file);
    serde_json::to_writer(&mut file, data)
        .map_err(|error| format!("Cannot serialize render worker file: {error}"))?;
    file.flush()
        .map_err(|error| format!("Cannot write render worker file: {error}"))
}

pub fn worker_entry(stage: &Path) -> Result<(), String> {
    let stage = absolute(stage)?;
    let mut request: Request = read_json(&stage.join("request.json"))?;
    if request.freeze_cache_budget.is_some() || request.float_mix {
        let current = std::env::current_dir().map_err(|error| error.to_string())?;
        crate::plugins::relink_for_export(&mut request.project, &request.directory, &current);
    }
    let phase_path = stage.join("progress.json");
    let result = if let Some(budget) = request.freeze_cache_budget {
        let output = request.output(&stage);
        crate::audio::render_frozen_instrument_outputs(
            &request.project, &request.directory, &output, request.options.sample_rate, budget, None,
        ).map(|()| ExportReport { destination: output.clone(), files: vec![export::ExportedFile {
            path: output, track: None, format: "Multi-output Float32 WAV".into(),
        }] })
    } else if request.float_mix {
        let render = || {
            request.project.validate()?;
            let output = request.output(&stage);
            let _ = write_json(&phase_path, &ExportPhase::Rendering);
            crate::audio::render_delivery_wav(&request.project, &request.directory, &output,
                request.options, true, &AtomicBool::new(false))?;
            Ok(ExportReport { destination: output.clone(), files: vec![export::ExportedFile {
                path: output, track: None, format: "Float32 WAV".into(),
            }] })
        };
        render()
    } else { export::export_audio_reported(
        &request.project,
        &request.directory,
        &request.output(&stage),
        request.kind,
        request.options,
        &AtomicBool::new(false),
        |phase| {
            let _ = write_json(&phase_path, &phase);
        },
    ) };
    write_json(&stage.join("result.json"), &result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{export::RenderQuality, model::TrackKind};
    use std::sync::Arc;

    #[test]
    fn subprocess_fixture() {
        let Ok(mode) = std::env::var("NOCTAVE_EXPORT_WORKER_FIXTURE") else {
            return;
        };
        match mode.as_str() {
            "stall" => std::thread::sleep(Duration::from_secs(30)),
            "fail" => std::process::exit(73),
            _ => worker_entry(Path::new(&std::env::args_os().last().unwrap())).unwrap(),
        }
    }

    fn child_fixture(mode: &str) -> Command {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args(["--exact", "export_worker::tests::subprocess_fixture"])
            .env("NOCTAVE_EXPORT_WORKER_FIXTURE", mode);
        command
    }

    fn request(directory: &Path) -> Request {
        let path = directory.join("source.wav");
        let mut wav = hound::WavWriter::create(
            &path,
            hound::WavSpec {
                channels: 1,
                sample_rate: 8_000,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )
        .unwrap();
        for _ in 0..800 {
            wav.write_sample(8192_i16).unwrap();
        }
        wav.finalize().unwrap();
        let mut project = Project::new();
        let id = project.add_track(TrackKind::Audio);
        project.import_wav(path, id, 0.0, directory).unwrap();
        Request {
            project,
            directory: directory.to_owned(),
            kind: ExportKind::Mix,
            float_mix: false,
            freeze_cache_budget: None,
            options: ExportOptions {
                quality: RenderQuality::Draft,
                sample_rate: 8_000,
                ..Default::default()
            },
        }
    }

    #[test]
    fn successful_child_publishes_a_real_mix_and_rebases_the_report() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("demo.wav");
        let report = run_worker(
            request(root.path()),
            &file,
            &AtomicBool::new(false),
            |_| {},
            child_fixture("render"),
        )
        .unwrap();
        assert_eq!(
            report.destination.canonicalize().unwrap(),
            file.canonicalize().unwrap()
        );
        assert_eq!(report.files[0].path, report.destination);
        let wave = crate::model::load_wave(file).unwrap();
        assert!((wave.samples[0][0] - 0.25).abs() < 1e-6);
    }

    #[test]
    fn cancellation_and_failure_discard_only_the_staged_files() {
        for mode in ["stall", "fail"] {
            let root = tempfile::tempdir().unwrap();
            let file = root.path().join("existing.wav");
            fs::write(&file, b"previous delivery").unwrap();
            let cancelled = Arc::new(AtomicBool::new(false));
            let result = run_worker(
                request(root.path()),
                &file,
                &cancelled,
                |_| {
                    if mode == "stall" {
                        let cancelled = cancelled.clone();
                        std::thread::spawn(move || {
                            std::thread::sleep(Duration::from_millis(200));
                            cancelled.store(true, Ordering::Release);
                        });
                    }
                },
                child_fixture(mode),
            );
            let error = result.unwrap_err();
            assert!(
                error.contains(if mode == "stall" {
                    "cancelled"
                } else {
                    "stopped"
                }),
                "{error}"
            );
            assert_eq!(fs::read(file).unwrap(), b"previous delivery");
            assert!(fs::read_dir(root.path()).unwrap().all(|entry| {
                !entry
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".noctave-render-")
            }));
        }
    }
}
