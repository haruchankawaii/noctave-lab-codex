//! Simultaneous terminal-channel exports. Shared bus DSP and detector inputs
//! are rendered once, so nonlinear groups and return tails remain intact.
use super::*;

/// Resolve the same mute/solo and group-output policy used by the renderer,
/// without loading any instrument or third-party effect.
pub fn routed_stem_nodes(project: &Project) -> Result<Vec<Uuid>, String> {
    let runtime = external_drum_runtime_project(project);
    Ok(routed_audio::RoutingRuntime::new(&runtime)?
        .terminal_nodes()
        .into_iter()
        .filter_map(|(_, id)| {
            (runtime.routing.find_bus(id).is_some()
                || runtime
                    .find_track(id)
                    .is_some_and(|track| !track.clips.is_empty() || track.render_cache.is_some()))
            .then_some(id)
        })
        .collect())
}

/// Render selected channels which actually feed Master. These IDs may identify
/// source tracks or mixer buses. Every source remains active; master processing
/// is measured for validation but is excluded from the captured float WAVs.
pub fn render_routed_stems_with_cancel(
    project: &Project,
    directory: &Path,
    destinations: &[(Uuid, PathBuf)],
    rate: u32,
    high_quality: bool,
    cancelled: &AtomicBool,
) -> Result<(), String> {
    let check_cancel = || {
        if cancelled.load(Ordering::Relaxed) {
            Err("Routed stem export cancelled; sources and existing files preserved".to_string())
        } else {
            Ok(())
        }
    };
    check_cancel()?;
    project.validate()?;
    if !(8_000..=192_000).contains(&rate) {
        return Err("Export sample rate must be between 8 and 192 kHz".into());
    }
    if destinations.is_empty() || destinations.len() > 160 {
        return Err("Routed stem export requires between one and 160 terminal channels".into());
    }
    let mut ids = HashSet::new();
    let mut paths = HashSet::new();
    for (id, destination) in destinations {
        if !ids.insert(*id) || !paths.insert(destination.clone()) {
            return Err("Routed stem channel IDs and destinations must be unique".into());
        }
        protect_render_destination(project, directory, destination)?;
        if destination.exists() {
            return Err("Routed stem export preserves existing destination files".into());
        }
    }
    let mut source = project.clone();
    source.loop_region = None;
    let runtime = external_drum_runtime_project(project);
    let eligibility = routed_audio::RoutingRuntime::new(&runtime)?.audible_nodes();
    for (index, track) in source.tracks.iter_mut().enumerate() {
        track.monitor = false;
        track.armed = false;
        if high_quality {
            let audible = eligibility[index];
            if audible
                && track.kind == TrackKind::Midi
                && !track.has_instrument()
                && track.render_cache.is_some()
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
        }
    }
    let source_end = source.playback_clip_end_beats();
    if source_end <= 0.0 {
        return Err("There are no clips to export".into());
    }
    let render_rate = if high_quality {
        rate.checked_mul(2).ok_or("Render sample rate overflow")?
    } else {
        rate
    };
    check_cancel()?;
    let mut renderer = Renderer::new(source.clone(), directory, render_rate)?;
    renderer.prepare_offline_sources(check_cancel)?;
    renderer.limit_output = false;
    let routing = renderer
        .routing
        .as_ref()
        .ok_or("Routed capture requires a routing graph")?;
    let terminals = routing.terminal_nodes();
    if destinations
        .iter()
        .any(|(id, _)| !terminals.iter().any(|(_, terminal)| id == terminal))
    {
        return Err("An exported channel is not an audible terminal output to Master".into());
    }
    let master_latency = renderer.master_effects.latency_frames();
    let mut capture = MixCapture {
        tracks: routing.plan.nodes.iter().map(|_| None).collect(),
        offset: 0,
        nonfinite_master: false,
    };
    let mut indices = Vec::with_capacity(destinations.len());
    for (id, _) in destinations {
        let index = terminals
            .iter()
            .find(|(_, terminal)| id == terminal)
            .unwrap()
            .0;
        indices.push(index);
        capture.tracks[index] = Some(MixCaptureTrack {
            id: *id,
            frames: [[0.0; 2]; BLOCK],
            master_delay: std::iter::repeat_n([0.0; 2], master_latency).collect(),
        });
    }
    renderer.mix_capture = Some(Box::new(capture));
    renderer.play();
    let latency = renderer.max_latency;
    let cached_end = renderer
        .tracks
        .iter()
        .filter(|track| track.frozen)
        .flat_map(|track| &track.audio)
        .map(|asset| asset.end)
        .fold(0.0_f64, f64::max);
    let end = source_end.max(cached_end);
    let audio_frames = (source.seconds_at_beat(end) * f64::from(render_rate)).ceil() as usize
        + effect_render_tail_frames(&renderer);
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
    let mut partials = Vec::new();
    let mut published = Vec::new();
    let result = (|| -> Result<(), String> {
        let mut writers = Vec::with_capacity(destinations.len());
        let mut decimators = Vec::with_capacity(destinations.len());
        for (_, destination) in destinations {
            check_cancel()?;
            let partial =
                destination.with_file_name(format!("routed-{}.partial.wav", Uuid::new_v4()));
            let file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&partial)
                .map_err(|error| error.to_string())?;
            partials.push(partial);
            writers.push(
                hound::WavWriter::new(
                    std::io::BufWriter::new(file),
                    hound::WavSpec {
                        channels: 2,
                        sample_rate: rate,
                        bits_per_sample: 32,
                        sample_format: hound::SampleFormat::Float,
                    },
                )
                .map_err(|error| error.to_string())?,
            );
            decimators.push(high_quality.then(ExportDecimator::new));
        }
        let mut block = [[0.0; 2]; BLOCK];
        let mut written = vec![0usize; destinations.len()];
        let mut done = 0usize;
        while done < total {
            check_cancel()?;
            let count = (total - done).min(BLOCK);
            renderer.render(&[], &mut block[..count])?;
            let capture = renderer
                .mix_capture
                .as_ref()
                .expect("Routed capture enabled");
            if capture.nonfinite_master {
                return Err("Audio processing produced non-finite routed export audio".into());
            }
            for (part, &node) in indices.iter().enumerate() {
                let stem = capture.tracks[node]
                    .as_ref()
                    .expect("Selected terminal capture");
                for (index, &frame) in stem.frames[..count].iter().enumerate() {
                    if done + index < latency {
                        continue;
                    }
                    if frame.iter().any(|sample| !sample.is_finite()) {
                        return Err(format!(
                            "Terminal channel {} produced non-finite audio",
                            stem.id
                        ));
                    }
                    let frame = if let Some(decimator) = &mut decimators[part] {
                        let Some(frame) = decimator.push(frame) else {
                            continue;
                        };
                        frame
                    } else {
                        frame
                    };
                    if written[part] >= output_frames {
                        continue;
                    }
                    written[part] += 1;
                    for sample in frame {
                        writers[part]
                            .write_sample(sample)
                            .map_err(|error| error.to_string())?;
                    }
                }
            }
            done += count;
        }
        renderer.validate_offline_source_output()?;
        if written.iter().any(|frames| *frames != output_frames) {
            return Err("A routed stem ended before its aligned output span".into());
        }
        for writer in writers {
            writer.finalize().map_err(|error| error.to_string())?;
        }
        check_cancel()?;
        // Link publication never replaces an existing file, including a path
        // created by another process after the initial destination check.
        for ((_, destination), partial) in destinations.iter().zip(&partials) {
            check_cancel()?;
            if let Err(link_error) = std::fs::hard_link(partial, destination) {
                // Portable fallback for removable/network filesystems without
                // hard links. create_new still prevents clobbering any file.
                let mut output = std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(destination)
                    .map_err(|error| format!("{link_error}; {error}"))?;
                let copied = std::fs::File::open(partial)
                    .and_then(|mut input| std::io::copy(&mut input, &mut output));
                drop(output);
                if let Err(error) = copied {
                    let _ = std::fs::remove_file(destination);
                    return Err(error.to_string());
                }
            }
            published.push(destination.clone());
        }
        Ok(())
    })();
    for partial in &partials {
        let _ = std::fs::remove_file(partial);
    }
    if result.is_err() {
        for destination in &published {
            let _ = std::fs::remove_file(destination);
        }
    }
    result
}
