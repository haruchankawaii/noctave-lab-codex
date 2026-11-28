//! Non-destructive offline mixes and portable, aligned stem/part bundles.
use crate::model::{ClipContent, Project, TrackKind};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RenderQuality {
    Draft,
    #[default]
    HighQuality,
}
impl RenderQuality {
    pub fn label(self) -> &'static str {
        match self {
            Self::Draft => "Draft",
            Self::HighQuality => "High Quality",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExportKind {
    Mix,
    Stems,
    GeneratedParts,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GeneratedPartKind {
    Harmony,
    Bass,
    Rhythm,
    Interpretation,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExportFormat {
    #[default]
    Wav,
    Flac,
}
impl ExportFormat {
    pub fn label(self) -> &'static str {
        match self {
            Self::Wav => "WAV (Lossless PCM24 / Float32)",
            Self::Flac => "FLAC (24-bit Lossless)",
        }
    }
    pub fn extension(self) -> &'static str {
        match self {
            Self::Wav => "wav",
            Self::Flac => "flac",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExportSelection {
    pub range: [f64; 2],
    pub include_tail: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExportOptions {
    pub quality: RenderQuality,
    pub sample_rate: u32,
    pub format: ExportFormat,
    pub selection: Option<ExportSelection>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExportPhase {
    Rendering,
    Encoding,
    Publishing,
}

impl ExportPhase {
    pub fn label(self) -> &'static str {
        match self {
            Self::Rendering => "Rendering audio…",
            Self::Encoding => "Encoding FLAC…",
            Self::Publishing => "Publishing export…",
        }
    }
}
impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            quality: RenderQuality::HighQuality,
            sample_rate: 48_000,
            format: ExportFormat::Wav,
            selection: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct GeneratedPart {
    pub track: Uuid,
    pub kind: GeneratedPartKind,
    pub legacy_detected: bool,
}

fn external_drum_part_is_active(project: &Project, track: &crate::model::Track) -> bool {
    use crate::external_drum_rack as rack;
    if rack::is_mt_track(track)
        && track
            .external_drum_rack
            .as_ref()
            .is_some_and(|state| state.enabled)
    {
        return track
            .external_drum_rack
            .as_ref()
            .is_some_and(|state| state.shared_instance);
    }
    let Some(ownership) = track.external_drum_pad else {
        return true;
    };
    let Some(source) = project.find_track(ownership.source_track) else {
        return true;
    };
    let Some(state) = &source.external_drum_rack else {
        return true;
    };
    if state.enabled && rack::is_mt_track(source) {
        return !state.shared_instance
            || !state.bindings.iter().any(|binding| {
                binding.track_id == track.id
                    && rack::owned_pad(project, source.id, binding).is_some()
            });
    }
    // Inactive racks use their original arrangement; their owned copies are
    // runtime-muted. Stale ownership or a missing source leaves an independent
    // audible track, so its generated provenance remains exportable.
    !state.bindings.iter().any(|binding| {
        binding.track_id == track.id && rack::owned_pad(project, source.id, binding).is_some()
    })
}

/// Old projects lack a durable marker. Only known generator names paired with
/// a musical role and retained generator evidence are migrated for export.
/// New generated tracks remain identifiable after renaming or MIDI edits.
pub fn generated_parts(project: &Project) -> Vec<GeneratedPart> {
    let runtime = crate::audio::external_drum_runtime_project(project);
    project
        .tracks
        .iter()
        .filter(|track| {
            external_drum_part_is_active(project, track)
                && track.kind == TrackKind::Midi
                && runtime
                    .find_track(track.id)
                    .unwrap()
                    .clips
                    .iter()
                    .any(|clip| matches!(clip.content, ClipContent::Midi { .. }))
        })
        .filter_map(|track| {
            if let Some(kind) = track.generated_part {
                return Some(GeneratedPart {
                    track: track.id,
                    kind,
                    legacy_detected: false,
                });
            }
            let source_linked = track.clips.iter().any(|clip| clip.source_clip.is_some());
            let harmony_evidence = track.clips.iter().any(|clip| {
                project.harmony.iter().any(|event| {
                    event.chord.is_some()
                        && event.start_beat < clip.end_beat()
                        && event.start_beat + event.length_beats > clip.start_beat
                })
            });
            let kind = match track.role.as_deref() {
                Some("Harmony") if track.name.starts_with("Harmony · ") && harmony_evidence => {
                    GeneratedPartKind::Harmony
                }
                Some("Bass") if track.name.starts_with("Bass · ") && source_linked => {
                    GeneratedPartKind::Bass
                }
                Some("drums") if track.name.starts_with("Drums · ") && source_linked => {
                    GeneratedPartKind::Rhythm
                }
                _ if track.name.starts_with("Interpreted · ") && source_linked => {
                    GeneratedPartKind::Interpretation
                }
                _ => return None,
            };
            Some(GeneratedPart {
                track: track.id,
                kind,
                legacy_detected: true,
            })
        })
        .collect()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ExportedFile {
    pub path: PathBuf,
    pub track: Option<Uuid>,
    pub format: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ExportReport {
    pub destination: PathBuf,
    pub files: Vec<ExportedFile>,
}

#[derive(Serialize)]
struct BundleManifest {
    version: u32,
    project_id: Uuid,
    project_name: String,
    kind: ExportKind,
    quality: RenderQuality,
    sample_rate: u32,
    audio_format: &'static str,
    start_beat: f64,
    body_end_beat: f64,
    master_processing_included: bool,
    description: &'static str,
    parts: Vec<ManifestPart>,
}

#[derive(Serialize)]
struct ManifestPart {
    track: Uuid,
    #[serde(skip_serializing_if = "Option::is_none")]
    mixer_node: Option<crate::routing::MixerNode>,
    track_name: String,
    role: Option<String>,
    generated_kind: Option<GeneratedPartKind>,
    legacy_detected: bool,
    clips: Vec<Uuid>,
    source_clips: Vec<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    wav: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    flac: Option<String>,
    midi: Option<String>,
}

struct TempFileGuard(PathBuf);

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn convert_float_wav_to_flac_24(wav_path: &Path, flac_path: &Path) -> Result<(), String> {
    let wave = crate::model::load_wave(wav_path)?;
    crate::flac::encode_flac_24(flac_path, wave.sample_rate, 2, wave.samples.as_flattened())
}

fn bundle_audio_format_label(format: ExportFormat) -> &'static str {
    match format {
        ExportFormat::Wav => "stereo IEEE float32 WAV",
        ExportFormat::Flac => "stereo 24-bit lossless FLAC",
    }
}

fn bundle_file_format_label(format: ExportFormat) -> String {
    match format {
        ExportFormat::Wav => "float32 WAV".into(),
        ExportFormat::Flac => "FLAC 24-bit".into(),
    }
}

/// Mixes are PCM24 WAV or 24-bit lossless FLAC. Bundles contain stereo
/// float32 WAV or 24-bit FLAC stems, and generated parts additionally retain
/// editable MIDI. All files retain absolute song timing from zero. Stems honor
/// mute/solo; generated parts include all identified parts, including muted
/// alternatives. Bundle destinations must be new folders. A sibling staging
/// folder is published only after all renders, MIDI files and the manifest
/// succeed.
pub fn export_audio(
    project: &Project,
    directory: &Path,
    destination: &Path,
    kind: ExportKind,
    options: ExportOptions,
    cancelled: &AtomicBool,
) -> Result<ExportReport, String> {
    export_audio_reported(project, directory, destination, kind, options, cancelled, |_| {})
}

pub(crate) fn export_audio_reported(
    project: &Project,
    directory: &Path,
    destination: &Path,
    kind: ExportKind,
    options: ExportOptions,
    cancelled: &AtomicBool,
    mut progress: impl FnMut(ExportPhase),
) -> Result<ExportReport, String> {
    check_cancel(cancelled)?;
    project.validate()?;
    if !(8_000..=192_000).contains(&options.sample_rate) {
        return Err("Export sample rate must be between 8 and 192 kHz".into());
    }
    if options.selection.is_some() && kind != ExportKind::Mix {
        return Err("Export Selection produces a stereo master mix".into());
    }
    // Capture roots before a third-party plugin can change the process CWD.
    let current = std::env::current_dir().map_err(|error| error.to_string())?;
    let directory = absolute(&current, directory);
    let destination = absolute(&current, destination);
    let mut resolved = project.clone();
    crate::plugins::relink_for_export(&mut resolved, &directory, &current);
    check_cancel(cancelled)?;
    let project = &resolved;
    progress(ExportPhase::Rendering);
    if kind == ExportKind::Mix {
        return match options.format {
            ExportFormat::Wav => {
                crate::audio::render_delivery_wav(
                    project,
                    &directory,
                    &destination,
                    options,
                    false,
                    cancelled,
                )?;
                Ok(ExportReport {
                    files: vec![ExportedFile {
                        path: destination.clone(),
                        track: None,
                        format: "PCM24 WAV".into(),
                    }],
                    destination,
                })
            }
            ExportFormat::Flac => {
                if destination.is_dir() {
                    return Err("Choose a file path for the FLAC export".into());
                }
                crate::audio::protect_render_destination(project, &directory, &destination)?;
                let parent = destination
                    .parent()
                    .filter(|p| p.is_dir())
                    .ok_or_else(|| "Choose an existing folder for the export".to_string())?;
                let token = Uuid::new_v4();
                let tmp_wav = TempFileGuard(parent.join(format!(".noctave-flac-src-{token}.wav")));
                let stage_flac =
                    TempFileGuard(parent.join(format!(".noctave-flac-stage-{token}.flac")));
                crate::audio::render_delivery_wav(
                    project,
                    &directory,
                    &tmp_wav.0,
                    options,
                    true,
                    cancelled,
                )?;
                check_cancel(cancelled)?;
                progress(ExportPhase::Encoding);
                convert_float_wav_to_flac_24(&tmp_wav.0, &stage_flac.0)?;
                check_cancel(cancelled)?;
                std::fs::rename(&stage_flac.0, &destination)
                    .map_err(|error| format!("Cannot write FLAC export: {error}"))?;
                Ok(ExportReport {
                    files: vec![ExportedFile {
                        path: destination.clone(),
                        track: None,
                        format: "FLAC 24-bit".into(),
                    }],
                    destination,
                })
            }
        };
    }
    if destination.exists() {
        return Err("Choose a new export folder; existing folders are preserved".into());
    }
    let parent = destination
        .parent()
        .filter(|parent| parent.is_dir())
        .ok_or("Export folder needs an existing parent directory")?;
    if kind == ExportKind::Stems && !project.routing.is_empty() {
        return export_routed_bundle(
            project,
            &directory,
            &destination,
            parent,
            options,
            cancelled,
            &mut progress,
        );
    }
    let parts = generated_parts(project);
    let runtime = crate::audio::external_drum_runtime_project(project);
    let any_solo = runtime.tracks.iter().any(|track| track.solo);
    let selected: Vec<_> = project
        .tracks
        .iter()
        .filter(|track| match kind {
            ExportKind::Stems => {
                runtime
                    .find_track(track.id)
                    .is_some_and(|effective| !effective.muted && (!any_solo || effective.solo))
                    && runtime
                        .find_track(track.id)
                        .is_some_and(|effective| !effective.clips.is_empty())
            }
            ExportKind::GeneratedParts => parts.iter().any(|part| part.track == track.id),
            ExportKind::Mix => unreachable!(),
        })
        .collect();
    if selected.is_empty() {
        return Err(match kind {
            ExportKind::GeneratedParts => "There are no identified generated MIDI parts to export",
            _ => "There are no audible track stems to export",
        }
        .into());
    }
    let staging = parent.join(format!(".noctave-export-{}.partial", Uuid::new_v4()));
    std::fs::create_dir(&staging).map_err(|error| error.to_string())?;
    let result = (|| {
        let mut manifest = BundleManifest {
            version: 1,
            project_id: project.id,
            project_name: project.name.clone(),
            kind,
            quality: options.quality,
            sample_rate: options.sample_rate,
            audio_format: bundle_audio_format_label(options.format),
            start_beat: 0.0,
            body_end_beat: project.playback_clip_end_beats().max(
                if options.quality == RenderQuality::Draft {
                    runtime
                        .tracks
                        .iter()
                        .flat_map(|track| {
                            let full_end = track
                                .render_cache
                                .as_ref()
                                .filter(|cache| {
                                    project.find_track(track.id).is_some_and(|original| {
                                        cache.signature == project.render_signature(original)
                                    })
                                })
                                .map_or(0.0_f64, |cache| cache.length_beats);
                            let region_end = project
                                .find_track(track.id)
                                .map(|original| {
                                    project
                                        .valid_region_caches(original)
                                        .into_iter()
                                        .map(|rc| rc.render_end_beat)
                                        .fold(0.0_f64, f64::max)
                                })
                                .unwrap_or(0.0_f64);
                            [full_end, region_end]
                        })
                        .fold(0.0_f64, f64::max)
                } else {
                    0.0
                },
            ),
            master_processing_included: false,
            description: "Song-aligned post-track-effect/fader/pan contributions; master gain and effects excluded. Audio tails follow the complete arrangement. MIDI retains tempo and musical timing. Parts without a sound source are exported as MIDI only.",
            parts: Vec::new(),
        };
        let mut files = Vec::new();
        for (index, track) in selected.iter().enumerate() {
            check_cancel(cancelled)?;
            let base = format!("{:03}-{}", index + 1, safe_name(&track.name));
            let isolated = isolated_track(project, track.id);
            let mut wav = None;
            let mut flac = None;
            let mut midi = None;
            let usable_cache = options.quality == RenderQuality::Draft
                && (track.render_cache.as_ref().is_some_and(|cache| {
                    cache.signature == project.render_signature(track)
                        && absolute(&directory, Path::new(&cache.path)).is_file()
                }) || project
                    .valid_region_caches(track)
                    .into_iter()
                    .any(|rc| absolute(&directory, Path::new(&rc.path)).is_file()));
            if track.kind != TrackKind::Midi || track.has_instrument() || usable_cache {
                let filename = format!("{base}.{}", options.format.extension());
                let out_path = staging.join(&filename);
                let tmp_guard = (options.format == ExportFormat::Flac)
                    .then(|| TempFileGuard(staging.join(format!(".tmp-{base}.wav"))));
                let render_target = tmp_guard.as_ref().map_or(out_path.as_path(), |g| &g.0);
                progress(ExportPhase::Rendering);
                crate::audio::render_export_wav_with_cancel(
                    &isolated,
                    &directory,
                    render_target,
                    options.sample_rate,
                    options.quality == RenderQuality::HighQuality,
                    true,
                    cancelled,
                )?;
                if let Some(tmp_wav) = tmp_guard {
                    check_cancel(cancelled)?;
                    progress(ExportPhase::Encoding);
                    convert_float_wav_to_flac_24(&tmp_wav.0, &out_path)?;
                    flac = Some(filename.clone());
                } else {
                    wav = Some(filename.clone());
                }
                files.push(ExportedFile {
                    path: destination.join(&filename),
                    track: Some(track.id),
                    format: bundle_file_format_label(options.format),
                });
            } else if kind == ExportKind::Stems {
                return Err(format!(
                    "MIDI track '{}' needs an instrument or valid cache before stem export",
                    track.name
                ));
            }
            if kind == ExportKind::GeneratedParts {
                let filename = format!("{base}.mid");
                // Keep other clips as render duration context above; MIDI must
                // contain only the chosen part, without changing its position.
                let mut midi_project = Project::new();
                midi_project.version = project.version;
                midi_project.name = project.name.clone();
                midi_project.bpm = project.bpm;
                midi_project.tempo_map = project.tempo_map.clone();
                midi_project.time_signature = project.time_signature;
                let mut midi_track = if track
                    .external_drum_rack
                    .as_ref()
                    .is_some_and(|rack| rack.enabled && rack.shared_instance)
                {
                    runtime.find_track(track.id).unwrap().clone()
                } else {
                    (*track).clone()
                };
                midi_track.external_drum_rack = None;
                midi_project.tracks.push(midi_track);
                midi_project.export_midi(staging.join(&filename))?;
                files.push(ExportedFile {
                    path: destination.join(&filename),
                    track: Some(track.id),
                    format: "MIDI".into(),
                });
                midi = Some(filename);
            }
            let generated = parts.iter().find(|part| part.track == track.id);
            manifest.parts.push(ManifestPart {
                track: track.id,
                mixer_node: None,
                track_name: track.name.clone(),
                role: track.role.clone(),
                generated_kind: generated.map(|part| part.kind),
                legacy_detected: generated.is_some_and(|part| part.legacy_detected),
                clips: runtime
                    .find_track(track.id)
                    .unwrap()
                    .clips
                    .iter()
                    .map(|clip| clip.id)
                    .collect(),
                source_clips: runtime
                    .find_track(track.id)
                    .unwrap()
                    .clips
                    .iter()
                    .filter_map(|clip| clip.source_clip)
                    .collect(),
                wav,
                flac,
                midi,
            });
        }
        check_cancel(cancelled)?;
        let bytes = serde_json::to_vec_pretty(&manifest).map_err(|error| error.to_string())?;
        std::fs::write(staging.join("manifest.json"), bytes).map_err(|error| error.to_string())?;
        check_cancel(cancelled)?;
        if destination.exists() {
            return Err(
                "Export folder appeared during rendering; existing folder preserved".into(),
            );
        }
        std::fs::rename(&staging, &destination).map_err(|error| error.to_string())?;
        Ok(ExportReport { destination, files })
    })();
    if result.is_err() {
        // This UUID-named folder was created exclusively by this operation.
        let _ = std::fs::remove_dir_all(&staging);
    }
    result
}

/// A shared nonlinear bus cannot be partitioned into independently soloed
/// tracks. Export its actual output once, alongside direct channels and returns.
fn export_routed_bundle(
    project: &Project,
    directory: &Path,
    destination: &Path,
    parent: &Path,
    options: ExportOptions,
    cancelled: &AtomicBool,
    progress: &mut impl FnMut(ExportPhase),
) -> Result<ExportReport, String> {
    use crate::routing::MixerNode;
    let nodes = crate::audio::routed_stem_nodes(project)?;
    if nodes.is_empty() {
        return Err("There are no audible terminal outputs to Master for stem export".into());
    }
    let staging = parent.join(format!(".noctave-export-{}.partial", Uuid::new_v4()));
    std::fs::create_dir(&staging).map_err(|error| error.to_string())?;
    let result = (|| {
        let mut manifest = BundleManifest {
            version: 2,
            project_id: project.id,
            project_name: project.name.clone(),
            kind: ExportKind::Stems,
            quality: options.quality,
            sample_rate: options.sample_rate,
            audio_format: bundle_audio_format_label(options.format),
            start_beat: 0.0,
            body_end_beat: project.playback_clip_end_beats(),
            master_processing_included: false,
            description: "Simultaneous terminal outputs feeding Master: direct tracks, group buses and returns after their inserts, faders, pan and route delay compensation. All sources and sidechains stay active. Grouped children are not duplicated. Shared nonlinear processing and return tails are preserved; stems sum to the premaster input, excluding master gain and effects. mixer_node distinguishes track and bus UUIDs.",
            parts: Vec::new(),
        };
        let mut files = Vec::with_capacity(nodes.len());
        let mut destinations = Vec::with_capacity(nodes.len());
        let mut tmp_guards = Vec::new();
        let mut flac_jobs = Vec::new();
        for (index, &id) in nodes.iter().enumerate() {
            let (name, role, node, clips, source_clips) =
                if let Some(track) = project.find_track(id) {
                    (
                        track.name.clone(),
                        track.role.clone(),
                        MixerNode::Track(id),
                        track.clips.iter().map(|clip| clip.id).collect(),
                        track
                            .clips
                            .iter()
                            .filter_map(|clip| clip.source_clip)
                            .collect(),
                    )
                } else if let Some(bus) = project.routing.find_bus(id) {
                    (
                        bus.name.clone(),
                        Some("Mixer bus".into()),
                        MixerNode::Bus(id),
                        Vec::new(),
                        Vec::new(),
                    )
                } else {
                    return Err("An exported mixer channel no longer exists".into());
                };
            let base = format!("{:03}-{}", index + 1, safe_name(&name));
            let filename = format!("{base}.{}", options.format.extension());
            let final_stage_path = staging.join(&filename);
            let (wav, flac) = match options.format {
                ExportFormat::Wav => {
                    destinations.push((id, final_stage_path));
                    (Some(filename.clone()), None)
                }
                ExportFormat::Flac => {
                    let tmp_path = staging.join(format!(".tmp-{base}.wav"));
                    destinations.push((id, tmp_path.clone()));
                    flac_jobs.push((tmp_path.clone(), final_stage_path));
                    tmp_guards.push(TempFileGuard(tmp_path));
                    (None, Some(filename.clone()))
                }
            };
            files.push(ExportedFile {
                path: destination.join(&filename),
                track: Some(id),
                format: bundle_file_format_label(options.format),
            });
            manifest.parts.push(ManifestPart {
                track: id,
                mixer_node: Some(node),
                track_name: name,
                role,
                generated_kind: None,
                legacy_detected: false,
                clips,
                source_clips,
                wav,
                flac,
                midi: None,
            });
        }
        crate::audio::render_routed_stems_with_cancel(
            project,
            directory,
            &destinations,
            options.sample_rate,
            options.quality == RenderQuality::HighQuality,
            cancelled,
        )?;
        for (tmp_wav, flac_dest) in &flac_jobs {
            check_cancel(cancelled)?;
            progress(ExportPhase::Encoding);
            convert_float_wav_to_flac_24(tmp_wav, flac_dest)?;
        }
        drop(tmp_guards);
        check_cancel(cancelled)?;
        std::fs::write(
            staging.join("manifest.json"),
            serde_json::to_vec_pretty(&manifest).map_err(|error| error.to_string())?,
        )
        .map_err(|error| error.to_string())?;
        check_cancel(cancelled)?;
        if destination.exists() {
            return Err(
                "Export folder appeared during rendering; existing folder preserved".into(),
            );
        }
        std::fs::rename(&staging, destination).map_err(|error| error.to_string())?;
        Ok(ExportReport {
            destination: destination.to_owned(),
            files,
        })
    })();
    if result.is_err() {
        // The exact UUID-owned staging directory was created by this call.
        if staging.parent() == Some(parent)
            && staging
                .file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with(".noctave-export-"))
        {
            let _ = std::fs::remove_dir_all(&staging);
        }
    }
    result
}

fn isolated_track(project: &Project, id: Uuid) -> Project {
    // Keep original faders and rack ownership for the renderer to combine.
    // Their product can exceed the document's per-fader limit while remaining
    // a valid unclipped float stem; serializing the product rejects that mix.
    let parent = project.find_track(id).and_then(|track| {
        let marker = track.external_drum_pad?;
        let source = project.find_track(marker.source_track)?;
        if !crate::external_drum_rack::is_mt_track(source) {
            return None;
        }
        let rack = source
            .external_drum_rack
            .as_ref()
            .filter(|rack| rack.enabled)?;
        rack.bindings
            .iter()
            .any(|binding| {
                binding.track_id == id
                    && crate::external_drum_rack::owned_pad(project, source.id, binding).is_some()
            })
            .then_some(source.id)
    });
    let mut isolated = project.clone();
    isolated.master_gain = 1.0;
    isolated.master_effects.clear();
    isolated.master_automation.clear();
    isolated.loop_region = None;
    for track in &mut isolated.tracks {
        let child_of_target = crate::external_drum_rack::shared_lane_source(project, track.id)
            .is_some_and(|(source, _)| source == id);
        track.muted = if child_of_target {
            track.muted
        } else {
            track.id != id && Some(track.id) != parent
        };
        // The shared parent projects its audible MIDI from child solo flags.
        // Keep those flags so an isolated kit stem matches the live mix.
        if !child_of_target {
            track.solo = false;
        }
        track.monitor = false;
        track.armed = false;
    }
    isolated
}

fn check_cancel(cancelled: &AtomicBool) -> Result<(), String> {
    if cancelled.load(Ordering::Relaxed) {
        Err("Export cancelled; project, sources and existing destinations preserved".into())
    } else {
        Ok(())
    }
}

fn absolute(root: &Path, path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_owned()
    } else {
        root.join(path)
    }
}

fn safe_name(name: &str) -> String {
    let safe: String = name
        .chars()
        .take(64)
        .map(|character| {
            if character.is_control() || "<>:\"/\\|?*".contains(character) {
                '_'
            } else {
                character
            }
        })
        .collect();
    let safe = safe.trim().trim_matches('.');
    if safe.is_empty() {
        "part".into()
    } else {
        safe.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effects::{AudioEffect, EffectKind, EffectSettings};
    use crate::model::{Clip, Note};

    fn fixture(directory: &Path) -> Project {
        let path = directory.join("source.wav");
        let mut writer = hound::WavWriter::create(
            &path,
            hound::WavSpec {
                channels: 2,
                sample_rate: 8_000,
                bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float,
            },
        )
        .unwrap();
        for index in 0..8000 {
            let value = (std::f32::consts::TAU * 400.0 * index as f32 / 8000.0).sin() * 0.1;
            writer.write_sample(value).unwrap();
            writer.write_sample(value * 0.8).unwrap();
        }
        writer.finalize().unwrap();
        let mut project = Project::new();
        for (name, start, pan) in [("Guitar:/?", 0.0, -0.25), ("Guitar:/?", 0.5, 0.4)] {
            let id = project.add_track(TrackKind::Audio);
            project.add_recorded_audio(&path, id, start, None).unwrap();
            let track = project.find_track_mut(id).unwrap();
            track.name = name.into();
            track.pan = pan;
            let mut effect = AudioEffect::new(EffectKind::Gain);
            effect.settings = EffectSettings::Gain { gain_db: -3.0 };
            track.effects.push(effect);
        }
        project
    }

    #[test]
    fn aligned_stems_sum_to_unmastered_mix_in_both_quality_modes_without_source_edits() {
        let directory = tempfile::tempdir().unwrap();
        let mut project = fixture(directory.path());
        project.master_gain = 0.5;
        project
            .master_effects
            .push(AudioEffect::new(EffectKind::Saturation));
        let before = serde_json::to_value(&project).unwrap();
        let source = std::fs::read(directory.path().join("source.wav")).unwrap();
        for quality in [RenderQuality::Draft, RenderQuality::HighQuality] {
            let destination = directory.path().join(format!("stems-{quality:?}"));
            let report = export_audio(
                &project,
                directory.path(),
                &destination,
                ExportKind::Stems,
                ExportOptions {
                    quality,
                    sample_rate: 8000,
                    ..Default::default()
                },
                &AtomicBool::new(false),
            )
            .unwrap();
            assert_eq!(report.files.len(), 2);
            assert_ne!(report.files[0].path, report.files[1].path);
            assert!(report.files.iter().all(|file| {
                !file
                    .path
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .contains(':')
            }));
            let waves = report
                .files
                .iter()
                .map(|file| crate::model::load_wave(&file.path).unwrap())
                .collect::<Vec<_>>();
            assert_eq!(waves[0].samples.len(), waves[1].samples.len());
            assert_eq!(waves[0].sample_rate, 8000);
            let mut dry = project.clone();
            dry.master_gain = 1.0;
            dry.master_effects.clear();
            dry.master_automation.clear();
            let mix = directory.path().join(format!("mix-{quality:?}.wav"));
            crate::audio::render_export_wav_with_cancel(
                &dry,
                directory.path(),
                &mix,
                8000,
                quality == RenderQuality::HighQuality,
                true,
                &AtomicBool::new(false),
            )
            .unwrap();
            let mix = crate::model::load_wave(&mix).unwrap();
            assert_eq!(mix.samples.len(), waves[0].samples.len());
            let error = mix
                .samples
                .iter()
                .zip(waves[0].samples.iter().zip(&waves[1].samples))
                .flat_map(|(sum, (a, b))| {
                    [0, 1].map(|channel| (sum[channel] - a[channel] - b[channel]).abs())
                })
                .fold(0.0_f32, f32::max);
            assert!(error < 1e-5, "stem reconstruction {quality:?}: {error}");
            let manifest: serde_json::Value =
                serde_json::from_slice(&std::fs::read(destination.join("manifest.json")).unwrap())
                    .unwrap();
            assert_eq!(manifest["master_processing_included"], false);
        }
        assert_eq!(serde_json::to_value(&project).unwrap(), before);
        assert_eq!(
            std::fs::read(directory.path().join("source.wav")).unwrap(),
            source
        );
    }

    #[test]
    fn routed_stems_preserve_shared_nonlinear_bus_return_and_detector_context() {
        use crate::routing::{self, EffectTarget, MixerNode, RoutingDestination, SidechainRoute};
        let directory = tempfile::tempdir().unwrap();
        let mut project = fixture(directory.path());
        let children: Vec<_> = project.tracks.iter().map(|track| track.id).collect();
        let group = routing::add_bus(&mut project, "Shared nonlinear group").unwrap();
        let return_bus = routing::add_bus(&mut project, "Echo return").unwrap();
        for &child in &children {
            routing::set_track_output(&mut project, child, RoutingDestination::Bus(group)).unwrap();
        }
        let mut saturation = AudioEffect::new(EffectKind::Saturation);
        saturation.settings = EffectSettings::Saturation {
            drive_db: 18.0,
            mix: 1.0,
        };
        let mut compressor = AudioEffect::new(EffectKind::Compressor);
        compressor.settings = EffectSettings::Compressor {
            threshold_db: -34.0,
            ratio: 8.0,
            attack_ms: 0.2,
            release_ms: 60.0,
            knee_db: 0.0,
            makeup_db: 0.0,
        };
        let target_effect = compressor.id;
        project.routing.find_bus_mut(group).unwrap().effects = vec![saturation, compressor];
        let mut echo = AudioEffect::new(EffectKind::Delay);
        echo.settings = EffectSettings::Delay {
            time_ms: 170.0,
            feedback: 0.3,
            mix: 1.0,
            repeats_low_pass_hz: None,
        };
        project
            .routing
            .find_bus_mut(return_bus)
            .unwrap()
            .effects
            .push(echo);
        routing::add_send(&mut project, MixerNode::Bus(group), return_bus).unwrap();
        let key = project.add_track(TrackKind::Audio);
        project
            .add_recorded_audio(directory.path().join("source.wav"), key, 0.0, None)
            .unwrap();
        routing::set_track_output(&mut project, key, RoutingDestination::None).unwrap();
        routing::set_sidechain(
            &mut project,
            SidechainRoute::new(
                MixerNode::Track(key),
                EffectTarget {
                    node: MixerNode::Bus(group),
                    effect: target_effect,
                },
            ),
        )
        .unwrap();
        project.master_gain = 0.4;
        project
            .master_effects
            .push(AudioEffect::new(EffectKind::GuitarDenoise));
        let before = serde_json::to_vec(&project).unwrap();
        let source_before = std::fs::read(directory.path().join("source.wav")).unwrap();
        for quality in [RenderQuality::Draft, RenderQuality::HighQuality] {
            let destination = directory.path().join(format!("routed-{quality:?}"));
            let report = export_audio(
                &project,
                directory.path(),
                &destination,
                ExportKind::Stems,
                ExportOptions {
                    quality,
                    sample_rate: 8_000,
                    ..Default::default()
                },
                &AtomicBool::new(false),
            )
            .unwrap();
            assert_eq!(
                report.files.len(),
                2,
                "Export groups/returns once, never their grouped children or detector"
            );
            assert!(
                report
                    .files
                    .iter()
                    .all(|file| matches!(file.track, Some(id) if id == group || id == return_bus))
            );
            let waves: Vec<_> = report
                .files
                .iter()
                .map(|file| crate::model::load_wave(&file.path).unwrap())
                .collect();
            let mut premaster = project.clone();
            premaster.master_gain = 1.0;
            premaster.master_effects.clear();
            premaster.master_automation.clear();
            let mix_path = directory.path().join(format!("premaster-{quality:?}.wav"));
            crate::audio::render_export_wav_with_cancel(
                &premaster,
                directory.path(),
                &mix_path,
                8_000,
                quality == RenderQuality::HighQuality,
                true,
                &AtomicBool::new(false),
            )
            .unwrap();
            let mix = crate::model::load_wave(mix_path).unwrap();
            assert!(
                waves
                    .iter()
                    .all(|wave| wave.samples.len() == mix.samples.len())
            );
            let error = mix
                .samples
                .iter()
                .zip(waves[0].samples.iter().zip(&waves[1].samples))
                .flat_map(|(mix, (left, right))| {
                    [0, 1].map(|channel| (mix[channel] - left[channel] - right[channel]).abs())
                })
                .fold(0.0_f32, f32::max);
            assert!(
                error < 2e-5,
                "Shared bus/return reconstruction {quality:?}: {error}"
            );
            let manifest: serde_json::Value =
                serde_json::from_slice(&std::fs::read(destination.join("manifest.json")).unwrap())
                    .unwrap();
            assert_eq!(manifest["version"], 2);
            assert!(
                manifest["parts"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|part| part["mixer_node"].get("Bus").is_some())
            );
        }
        assert_eq!(serde_json::to_vec(&project).unwrap(), before);
        assert_eq!(
            std::fs::read(directory.path().join("source.wav")).unwrap(),
            source_before
        );
        project.routing.find_bus_mut(group).unwrap().solo = true;
        assert_eq!(
            crate::audio::routed_stem_nodes(&project).unwrap(),
            vec![group, return_bus],
            "A solo bus retains the return fed by its own output"
        );
        project.routing.find_bus_mut(return_bus).unwrap().muted = true;
        assert_eq!(
            crate::audio::routed_stem_nodes(&project).unwrap(),
            vec![group],
            "A muted terminal return is omitted"
        );
    }

    #[test]
    fn generated_parts_survive_rename_include_muted_midi_and_preserve_absolute_timing() {
        let directory = tempfile::tempdir().unwrap();
        let mut project = Project::new();
        let id = project.add_track(TrackKind::Midi);
        let track = project.find_track_mut(id).unwrap();
        track.name = "My renamed part".into();
        track.generated_part = Some(GeneratedPartKind::Bass);
        track.muted = true;
        track.clips.push(Clip::midi(
            "Generated",
            4.0,
            2.0,
            vec![Note {
                pitch: 36,
                start_beat: 0.5,
                length_beats: 0.5,
                velocity: 0.8,
                string_position: None,
            }],
        ));
        let ordinary = project.add_track(TrackKind::Midi);
        project
            .find_track_mut(ordinary)
            .unwrap()
            .clips
            .push(Clip::midi("User MIDI", 0.0, 1.0, vec![]));
        assert_eq!(generated_parts(&project).len(), 1);
        let report = export_audio(
            &project,
            directory.path(),
            &directory.path().join("parts"),
            ExportKind::GeneratedParts,
            ExportOptions::default(),
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(report.files.len(), 1);
        assert_eq!(report.files[0].format, "MIDI");
        let bytes = std::fs::read(&report.files[0].path).unwrap();
        let midi = midly::Smf::parse(&bytes).unwrap();
        let mut tick = 0u64;
        let mut note_tick = None;
        for event in &midi.tracks[1] {
            tick += u64::from(event.delta.as_int());
            if let midly::TrackEventKind::Midi {
                message: midly::MidiMessage::NoteOn { vel, .. },
                ..
            } = event.kind
                && vel.as_int() > 0
            {
                note_tick = Some(tick);
            }
        }
        let midly::Timing::Metrical(resolution) = midi.header.timing else {
            panic!("metrical timing");
        };
        assert_eq!(
            note_tick,
            Some((4.5 * f64::from(resolution.as_int())) as u64)
        );
    }

    #[test]
    fn legacy_generated_drum_parts_follow_active_rack_ownership_without_exporting_archived_copies()
    {
        use crate::external_drum_rack as rack;
        use crate::model::PluginRef;

        let mut project = Project::new();
        let source = project.add_track(TrackKind::Midi);
        let parent = project.find_track_mut(source).unwrap();
        parent.generated_part = Some(GeneratedPartKind::Rhythm);
        parent.plugin = Some(PluginRef {
            path: "unavailable-MT.vst3".into(),
            class_id: rack::MT_CLASS_ID.into(),
            name: "MT-PowerDrumKit".into(),
            state: Vec::new(),
            parameters: Default::default(),
        });
        parent.clips.push(Clip::midi(
            "Generated source",
            2.0,
            2.0,
            [36, 38]
                .into_iter()
                .enumerate()
                .map(|(index, pitch)| Note {
                    pitch,
                    start_beat: index as f64,
                    length_beats: 0.25,
                    velocity: 0.8,
                    string_position: None,
                })
                .collect(),
        ));
        rack::create(&mut project, source).unwrap();
        // Historical 0.18 racks used one plug-in per nonempty pad.
        let plugin = project.find_track(source).unwrap().plugin.clone();
        project
            .tracks
            .retain(|track| track.id == source || !track.clips.is_empty());
        for track in &mut project.tracks {
            if track.id != source {
                track.plugin = plugin.clone();
            }
        }
        let state = project
            .find_track_mut(source)
            .unwrap()
            .external_drum_rack
            .as_mut()
            .unwrap();
        state.shared_instance = false;
        state
            .bindings
            .retain(|binding| [36, 38].contains(&binding.input_note));
        let children: Vec<_> = project
            .tracks
            .iter()
            .filter(|track| track.id != source)
            .map(|track| track.id)
            .collect();
        let part_ids = |project: &Project| {
            generated_parts(project)
                .into_iter()
                .map(|part| {
                    assert_eq!(part.kind, GeneratedPartKind::Rhythm);
                    assert!(!part.legacy_detected);
                    part.track
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(part_ids(&project), children);

        let mut disabled = project.clone();
        disabled
            .find_track_mut(source)
            .unwrap()
            .external_drum_rack
            .as_mut()
            .unwrap()
            .enabled = false;
        assert_eq!(part_ids(&disabled), vec![source]);

        let mut replaced = project.clone();
        replaced.find_track_mut(source).unwrap().plugin = None;
        replaced.find_track_mut(source).unwrap().native_instrument =
            Some(crate::synth::NativeInstrument::Synth(Default::default()));
        assert_eq!(part_ids(&replaced), vec![source]);

        // An unloaded source is a MIDI-only generated part. Its inactive pad
        // copies must not try loading the unavailable MT binary during export.
        replaced.find_track_mut(source).unwrap().native_instrument = None;
        let directory = tempfile::tempdir().unwrap();
        let exported = export_audio(
            &replaced,
            directory.path(),
            &directory.path().join("parts"),
            ExportKind::GeneratedParts,
            ExportOptions::default(),
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(exported.files.len(), 1);
        assert_eq!(exported.files[0].track, Some(source));
        assert_eq!(exported.files[0].format, "MIDI");

        let mut orphaned = project.clone();
        orphaned.tracks.retain(|track| track.id != source);
        assert_eq!(part_ids(&orphaned), children);

        let mut unrelated = disabled.clone();
        unrelated
            .find_track_mut(children[0])
            .unwrap()
            .external_drum_pad = None;
        assert_eq!(part_ids(&unrelated), vec![source, children[0]]);

        let mut missing_rack = project;
        missing_rack
            .find_track_mut(source)
            .unwrap()
            .external_drum_rack = None;
        assert_eq!(
            part_ids(&missing_rack),
            vec![source, children[0], children[1]]
        );
    }

    #[test]
    fn isolated_shared_drum_stem_preserves_soloed_voice_selection() {
        use crate::external_drum_rack as rack;
        let mut project = Project::new();
        let source = project.add_track(TrackKind::Midi);
        project.find_track_mut(source).unwrap().plugin = Some(crate::model::PluginRef {
            path: "unavailable-MT.vst3".into(),
            class_id: rack::MT_CLASS_ID.into(),
            name: "MT-PowerDrumKit".into(),
            state: Vec::new(),
            parameters: Default::default(),
        });
        rack::create(&mut project, source).unwrap();
        for pitch in [36, 38] {
            let lane = rack::add_pad(&mut project, source, pitch).unwrap();
            let track = project.find_track_mut(lane).unwrap();
            track.solo = pitch == 36;
            track.clips.push(Clip::midi(
                rack::pad_name(pitch),
                0.0,
                1.0,
                vec![Note {
                    pitch,
                    start_beat: 0.0,
                    length_beats: 0.25,
                    velocity: 0.8,
                    string_position: None,
                }],
            ));
        }
        let isolated = isolated_track(&project, source);
        let runtime = crate::audio::external_drum_runtime_project(&isolated);
        let pitches: Vec<_> = runtime
            .find_track(source)
            .unwrap()
            .clips
            .iter()
            .flat_map(Clip::effective_notes)
            .map(|note| note.pitch)
            .collect();
        assert_eq!(pitches, [36]);
    }

    #[test]
    fn shared_drum_exports_one_stem_and_edited_lane_midi_without_archive_or_plugin_reload() {
        use crate::external_drum_rack as rack;
        use crate::model::{PluginRef, TrackRenderCache};
        let directory = tempfile::tempdir().unwrap();
        let mut project = Project::new();
        project.master_gain = 1.0;
        let source = project.add_track(TrackKind::Midi);
        let parent = project.find_track_mut(source).unwrap();
        parent.gain = 1.0;
        parent.generated_part = Some(GeneratedPartKind::Rhythm);
        parent.plugin = Some(PluginRef {
            path: "unavailable-MT.vst3".into(),
            class_id: rack::MT_CLASS_ID.into(),
            name: "MT-PowerDrumKit".into(),
            state: Vec::new(),
            parameters: Default::default(),
        });
        rack::create(&mut project, source).unwrap();
        for (pitch, start) in [(36, 0.0), (38, 1.0)] {
            let lane = rack::add_pad(&mut project, source, pitch).unwrap();
            project.find_track_mut(lane).unwrap().clips.push(Clip::midi(
                "Edited voice",
                2.0,
                2.0,
                vec![Note {
                    pitch: 90,
                    start_beat: start,
                    length_beats: 0.25,
                    velocity: 0.8,
                    string_position: None,
                }],
            ));
        }
        // A source with no archive still exports the edited child lanes.
        assert!(project.find_track(source).unwrap().clips.is_empty());
        assert_eq!(
            generated_parts(&project)
                .iter()
                .map(|part| part.track)
                .collect::<Vec<_>>(),
            vec![source]
        );
        let cache = directory.path().join("shared-kit.wav");
        let mut writer = hound::WavWriter::create(
            &cache,
            hound::WavSpec {
                channels: 2,
                sample_rate: 8000,
                bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float,
            },
        )
        .unwrap();
        for _ in 0..16000 {
            writer.write_sample(0.02_f32).unwrap();
            writer.write_sample(0.02_f32).unwrap();
        }
        writer.finalize().unwrap();
        let signature = project.render_signature(project.find_track(source).unwrap());
        project.find_track_mut(source).unwrap().render_cache = Some(TrackRenderCache {
            path: cache.to_string_lossy().into_owned(),
            signature,
            length_beats: 4.0,
            storage: crate::cache::CacheStorage::Persistent,
        });
        let original = serde_json::to_vec(&project).unwrap();
        let options = ExportOptions {
            quality: RenderQuality::Draft,
            sample_rate: 8000,
            ..Default::default()
        };
        let stems = export_audio(
            &project,
            directory.path(),
            &directory.path().join("stems"),
            ExportKind::Stems,
            options,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(stems.files.len(), 1);
        assert_eq!(stems.files[0].track, Some(source));
        let wave = crate::model::load_wave(&stems.files[0].path).unwrap();
        assert!(wave.samples.iter().any(|frame| frame[0] > 0.019));
        let parts = export_audio(
            &project,
            directory.path(),
            &directory.path().join("parts"),
            ExportKind::GeneratedParts,
            options,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(parts.files.len(), 2);
        assert!(parts.files.iter().all(|file| file.track == Some(source)));
        let midi_path = &parts
            .files
            .iter()
            .find(|file| file.format == "MIDI")
            .unwrap()
            .path;
        let bytes = std::fs::read(midi_path).unwrap();
        let midi = midly::Smf::parse(&bytes).unwrap();
        let notes: Vec<_> = midi
            .tracks
            .iter()
            .flatten()
            .filter_map(|event| match event.kind {
                midly::TrackEventKind::Midi {
                    message: midly::MidiMessage::NoteOn { key, vel },
                    ..
                } if vel.as_int() > 0 => Some(key.as_int()),
                _ => None,
            })
            .collect();
        assert_eq!(notes, vec![36, 38]);
        let manifest: serde_json::Value = serde_json::from_slice(
            &std::fs::read(parts.destination.join("manifest.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(manifest["parts"].as_array().unwrap().len(), 1);
        assert_eq!(manifest["parts"][0]["clips"].as_array().unwrap().len(), 2);
        assert_eq!(serde_json::to_vec(&project).unwrap(), original);
    }

    #[test]
    fn hq_rerenders_the_native_instrument_and_preserves_the_draft_cache() {
        let directory = tempfile::tempdir().unwrap();
        let cache_path = directory.path().join("cache.wav");
        let mut writer = hound::WavWriter::create(
            &cache_path,
            hound::WavSpec {
                channels: 2,
                sample_rate: 8000,
                bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float,
            },
        )
        .unwrap();
        for _ in 0..24000 {
            writer.write_sample(0.02_f32).unwrap();
            writer.write_sample(0.02_f32).unwrap();
        }
        writer.finalize().unwrap();
        let bytes = std::fs::read(&cache_path).unwrap();
        let mut project = Project::new();
        let id = project.add_track(TrackKind::Midi);
        let track = project.find_track_mut(id).unwrap();
        track.native_instrument = Some(crate::synth::NativeInstrument::Synth(Default::default()));
        track.clips.push(Clip::midi(
            "Synth",
            0.0,
            2.0,
            vec![Note {
                pitch: 60,
                start_beat: 0.0,
                length_beats: 1.0,
                velocity: 0.8,
                string_position: None,
            }],
        ));
        let signature = project.render_signature(project.find_track(id).unwrap());
        project.find_track_mut(id).unwrap().render_cache = Some(crate::model::TrackRenderCache {
            path: cache_path.to_string_lossy().into_owned(),
            signature,
            length_beats: 6.0,
            storage: crate::cache::CacheStorage::Persistent,
        });
        let original = serde_json::to_value(&project).unwrap();
        for quality in [RenderQuality::Draft, RenderQuality::HighQuality] {
            export_audio(
                &project,
                directory.path(),
                &directory.path().join(format!("{quality:?}.wav")),
                ExportKind::Mix,
                ExportOptions {
                    sample_rate: 8000,
                    quality,
                    ..Default::default()
                },
                &AtomicBool::new(false),
            )
            .unwrap();
        }
        let draft = crate::model::load_wave(directory.path().join("Draft.wav")).unwrap();
        assert!((draft.samples[800][0] - 0.02).abs() < 1e-5);
        let hq = crate::model::load_wave(directory.path().join("HighQuality.wav")).unwrap();
        assert!(hq.samples[..4000].iter().any(|frame| frame[0] < -0.01));
        assert_eq!(std::fs::read(cache_path).unwrap(), bytes);
        assert_eq!(serde_json::to_value(&project).unwrap(), original);
    }

    #[test]
    fn failed_or_cancelled_bundle_never_publishes_partial_files_or_overwrites_sources() {
        let directory = tempfile::tempdir().unwrap();
        let mut project = fixture(directory.path());
        let existing = directory.path().join("existing");
        std::fs::create_dir(&existing).unwrap();
        std::fs::write(existing.join("keep"), b"owned by user").unwrap();
        assert!(
            export_audio(
                &project,
                directory.path(),
                &existing,
                ExportKind::Stems,
                ExportOptions::default(),
                &AtomicBool::new(false)
            )
            .is_err()
        );
        assert_eq!(
            std::fs::read(existing.join("keep")).unwrap(),
            b"owned by user"
        );
        let destination = directory.path().join("cancelled");
        assert!(
            export_audio(
                &project,
                directory.path(),
                &destination,
                ExportKind::Stems,
                ExportOptions::default(),
                &AtomicBool::new(true)
            )
            .is_err()
        );
        assert!(!destination.exists());
        let id = project.add_track(TrackKind::Midi);
        project.find_track_mut(id).unwrap().clips.push(Clip::midi(
            "Missing sound source",
            0.0,
            1.0,
            vec![],
        ));
        let failed = directory.path().join("failed");
        assert!(
            export_audio(
                &project,
                directory.path(),
                &failed,
                ExportKind::Stems,
                ExportOptions {
                    sample_rate: 8000,
                    ..Default::default()
                },
                &AtomicBool::new(false)
            )
            .is_err()
        );
        assert!(!failed.exists());
        assert!(std::fs::read_dir(directory.path()).unwrap().all(|entry| {
            !entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".noctave-export")
        }));
        let bytes = std::fs::read(directory.path().join("source.wav")).unwrap();
        assert!(
            export_audio(
                &project,
                directory.path(),
                &directory.path().join("source.wav"),
                ExportKind::Mix,
                ExportOptions::default(),
                &AtomicBool::new(false)
            )
            .is_err()
        );
        assert_eq!(
            std::fs::read(directory.path().join("source.wav")).unwrap(),
            bytes
        );
    }

    #[test]
    fn export_audio_writes_valid_24_bit_flac_mix_and_stems() {
        let directory = tempfile::tempdir().unwrap();
        let project = fixture(directory.path());

        let mix_flac = directory.path().join("master.flac");
        let mix_report = export_audio(
            &project,
            directory.path(),
            &mix_flac,
            ExportKind::Mix,
            ExportOptions {
                quality: RenderQuality::Draft,
                sample_rate: 8_000,
                format: ExportFormat::Flac,
                ..Default::default()
            },
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(mix_report.files.len(), 1);
        assert_eq!(mix_report.files[0].format, "FLAC 24-bit");
        let mix_bytes = std::fs::read(&mix_flac).unwrap();
        assert!(mix_bytes.len() >= 42);
        assert_eq!(&mix_bytes[0..4], b"fLaC");
        let sample_rate = ((mix_bytes[18] as u32) << 12)
            | ((mix_bytes[19] as u32) << 4)
            | ((mix_bytes[20] as u32) >> 4);
        let channels = ((mix_bytes[20] >> 1) & 0x07) + 1;
        let bits_per_sample = (((mix_bytes[20] & 0x01) << 4) | (mix_bytes[21] >> 4)) + 1;
        assert_eq!(sample_rate, 8_000);
        assert_eq!(channels, 2);
        assert_eq!(bits_per_sample, 24);
        assert!(std::fs::read_dir(directory.path()).unwrap().all(|entry| {
            !entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".noctave-flac-")
        }));

        // Source-protection still blocks overwriting a referenced clip path.
        let source_bytes = std::fs::read(directory.path().join("source.wav")).unwrap();
        assert!(
            export_audio(
                &project,
                directory.path(),
                &directory.path().join("source.wav"),
                ExportKind::Mix,
                ExportOptions {
                    quality: RenderQuality::Draft,
                    sample_rate: 8_000,
                    format: ExportFormat::Flac,
                    ..Default::default()
                },
                &AtomicBool::new(false),
            )
            .is_err()
        );
        assert_eq!(
            std::fs::read(directory.path().join("source.wav")).unwrap(),
            source_bytes
        );

        let stems_dir = directory.path().join("stems-flac");
        let stems_report = export_audio(
            &project,
            directory.path(),
            &stems_dir,
            ExportKind::Stems,
            ExportOptions {
                quality: RenderQuality::Draft,
                sample_rate: 8_000,
                format: ExportFormat::Flac,
                ..Default::default()
            },
            &AtomicBool::new(false),
        )
        .unwrap();
        assert!(!stems_report.files.is_empty());
        for file in &stems_report.files {
            assert_eq!(file.format, "FLAC 24-bit");
            assert_eq!(
                file.path.extension().and_then(|e| e.to_str()),
                Some("flac")
            );
            let stem_bytes = std::fs::read(&file.path).unwrap();
            assert_eq!(&stem_bytes[0..4], b"fLaC");
        }
        assert!(std::fs::read_dir(&stems_dir).unwrap().all(|entry| {
            !entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".tmp-")
        }));
        let manifest: serde_json::Value =
            serde_json::from_slice(&std::fs::read(stems_dir.join("manifest.json")).unwrap())
                .unwrap();
        assert_eq!(manifest["audio_format"], "stereo 24-bit lossless FLAC");
        let parts = manifest["parts"].as_array().unwrap();
        assert!(!parts.is_empty());
        assert!(parts.iter().all(|part| {
            part["flac"]
                .as_str()
                .is_some_and(|name| name.ends_with(".flac"))
                && part.get("wav").is_none()
        }));
    }
}
