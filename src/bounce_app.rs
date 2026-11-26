use super::*;
use noctave_lab::routing::{self, MixerNode, RoutingDestination};

struct BounceRequest {
    clip: Uuid,
    start: f64,
    end: f64,
    name: String,
    project: Project,
    signature: String,
}

impl BounceRequest {
    fn new(project: &Project, clip: Uuid) -> Result<Self, String> {
        let (track, source) = project
            .tracks
            .iter()
            .find_map(|track| {
                track
                    .clips
                    .iter()
                    .find(|candidate| candidate.id == clip)
                    .map(|source| (track, source))
            })
            .ok_or("The audio clip is no longer available")?;
        if !matches!(source.content, model::ClipContent::Audio { .. }) {
            return Err("Select an audio clip to bounce".into());
        }
        let node = MixerNode::Track(track.id);
        let graph = routing::compile(project)?;
        let root = graph
            .nodes
            .iter()
            .position(|candidate| *candidate == node)
            .ok_or("Missing mixer track")?;
        let mut needed = HashSet::from([root]);
        let mut pending = vec![root];
        while let Some(target) = pending.pop() {
            for (index, route) in graph.routes.iter().enumerate() {
                if (route.output == Some(target)
                    || route
                        .sends
                        .iter()
                        .any(|send| send.enabled && send.destination == target))
                    && needed.insert(index)
                {
                    pending.push(index);
                }
            }
            for key in graph
                .sidechains
                .iter()
                .filter(|key| key.enabled && key.target == target)
            {
                if needed.insert(key.source) {
                    pending.push(key.source);
                }
            }
        }
        let includes = |node| {
            graph
                .nodes
                .iter()
                .position(|entry| *entry == node)
                .is_some_and(|index| needed.contains(&index))
        };
        let mut isolated = Project::new();
        isolated.id = project.id;
        isolated.version = project.version.max(model::MIXER_ROUTING_PROJECT_VERSION);
        isolated.bpm = project.bpm;
        isolated.tempo_map = project.tempo_map.clone();
        isolated.time_signature = project.time_signature;
        isolated.sections.clone_from(&project.sections);
        isolated.cache_settings.enabled = false;
        isolated.tracks = project
            .tracks
            .iter()
            .filter(|track| {
                includes(MixerNode::Track(track.id))
                    || noctave_lab::external_drum_rack::shared_lane_source(project, track.id)
                        .is_some_and(|(parent, _)| includes(MixerNode::Track(parent)))
            })
            .cloned()
            .collect();
        isolated.routing.clone_from(&project.routing);
        let included_tracks: HashSet<_> = isolated.tracks.iter().map(|track| track.id).collect();
        isolated.routing.prune_missing_tracks(&included_tracks);
        isolated
            .routing
            .buses
            .retain(|bus| includes(MixerNode::Bus(bus.id)));
        isolated
            .routing
            .sidechains
            .retain(|key| key.enabled && includes(key.source) && includes(key.target.node));
        let buses: HashSet<_> = isolated.routing.buses.iter().map(|bus| bus.id).collect();
        let output = |destination| match destination {
            RoutingDestination::Bus(bus) if buses.contains(&bus) => destination,
            _ => RoutingDestination::None,
        };
        let retain_lanes = |lanes: &mut Vec<noctave_lab::automation::AutomationLane>| {
            lanes.retain(|lane| !matches!(lane.target, noctave_lab::automation::AutomationTarget::Send { bus } if !buses.contains(&bus)));
        };
        for dependency in &mut isolated.tracks {
            let is_source = dependency.id == track.id;
            if is_source {
                dependency.clips = vec![source.clone()];
                dependency.muted = false;
            }
            dependency.solo = false;
            dependency.armed = false;
            dependency.monitor = false;
            dependency.render_cache = None;
            dependency.region_caches.clear();
            retain_lanes(&mut dependency.automation);
            if noctave_lab::external_drum_rack::shared_lane_source(project, dependency.id).is_some()
            {
                continue;
            }
            let route = isolated.routing.track_route_mut_or_default(dependency.id);
            route.output = if is_source {
                RoutingDestination::Master
            } else {
                output(route.output)
            };
            route.sends.retain(|send| buses.contains(&send.bus));
        }
        for bus in &mut isolated.routing.buses {
            bus.solo = false;
            bus.output = output(bus.output);
            bus.sends.retain(|send| buses.contains(&send.bus));
            retain_lanes(&mut bus.automation);
        }
        isolated.validate()?;
        let signature = serde_json::to_string(&isolated).map_err(|error| error.to_string())?;
        Ok(Self {
            clip,
            start: source.start_beat,
            end: source.end_beat(),
            name: source.name.clone(),
            project: isolated,
            signature,
        })
    }
}

pub(super) struct PreparedBounce {
    project: Uuid,
    clip: Uuid,
    signature: String,
    start_beat: f64,
    name: String,
    asset: Option<PathBuf>,
    content: model::ClipContent,
}

impl Drop for PreparedBounce {
    fn drop(&mut self) {
        if let Some(path) = &self.asset {
            let _ = std::fs::remove_file(path);
        }
    }
}

impl App {
    pub(super) fn request_clip_bounce(&mut self, clip: Uuid) {
        if self.mix_busy() {
            self.message = "Finish the current recording or render before bouncing audio".into();
            return;
        }
        let request = match BounceRequest::new(&self.ui.project, clip) {
            Ok(request) => request,
            Err(error) => {
                self.message = error;
                return;
            }
        };
        self.stop_idea_preview(true);
        self.sync();
        let plugin_instrument = request
            .project
            .tracks
            .iter()
            .any(|track| track.plugin.is_some());
        if let Some(engine) = &self.engine
            && (plugin_instrument || routing::vst_effect_count(&request.project) > 0)
        {
            let source = request
                .project
                .tracks
                .iter()
                .find(|track| track.clips.iter().any(|item| item.id == clip))
                .unwrap()
                .id;
            let only_source =
                request.project.tracks.len() == 1 && request.project.routing.buses.is_empty();
            if only_source && !plugin_instrument {
                engine.request_track_effect_states(source);
            } else {
                engine.request_states();
            }
            self.snapshot = Some(SnapshotAction::Bounce {
                project: self.ui.project.id,
                clip,
            });
            self.message = "Capturing plug-in state for clip bounce…".into();
        } else {
            self.start_clip_bounce(self.ui.project.id, clip);
        }
    }

    pub(super) fn start_clip_bounce(&mut self, project: Uuid, clip: Uuid) {
        if project != self.ui.project.id {
            return;
        }
        let request = match BounceRequest::new(&self.ui.project, clip) {
            Ok(request) => request,
            Err(error) => {
                self.message = error;
                return;
            }
        };
        let directory = self.directory.clone();
        let (tx, rx) = mpsc::channel();
        let (progress_tx, progress_rx) = mpsc::channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        self.export_cancellation = Some(cancelled.clone());
        self.render_cancellations.push(cancelled.clone());
        self.export_progress = Some(progress_rx);
        self.export_running = true;
        self.jobs.push(rx);
        self.message = "Bouncing audio clip and insert tails…".into();
        let rate = self.settings.sample_rate.clamp(8_000, 192_000);
        std::thread::spawn(move || {
            let result = (|| {
                let relative = format!("assets/audio/bounce-{}.wav", Uuid::new_v4());
                let path = directory.join(&relative);
                std::fs::create_dir_all(path.parent().unwrap())
                    .map_err(|error| error.to_string())?;
                let mut prepared = PreparedBounce {
                    project,
                    clip: request.clip,
                    name: request.name,
                    signature: request.signature,
                    start_beat: request.start,
                    asset: Some(path.clone()),
                    content: model::ClipContent::Audio {
                        path: relative.clone(),
                        peaks: Vec::new(),
                        source_duration_seconds: 0.0,
                    },
                };
                let options = export::ExportOptions {
                    quality: export::RenderQuality::Draft,
                    sample_rate: rate,
                    selection: Some(export::ExportSelection {
                        range: [request.start, request.end],
                        include_tail: true,
                    }),
                    ..Default::default()
                };
                noctave_lab::export_worker::bounce_in_process_worker(
                    request.project,
                    &directory,
                    &path,
                    options,
                    &cancelled,
                    |phase| {
                        let _ = progress_tx.send(phase);
                    },
                )?;
                let mut wav = hound::WavReader::open(&path).map_err(|error| error.to_string())?;
                let frames = wav.duration();
                let chunk =
                    (frames as usize).div_ceil(512).max(1) * usize::from(wav.spec().channels);
                let source_duration_seconds = f64::from(frames) / f64::from(wav.spec().sample_rate);
                let mut peaks = Vec::with_capacity(512);
                for (index, sample) in wav.samples::<f32>().enumerate() {
                    if index % chunk == 0 {
                        if cancelled.load(Ordering::Relaxed) {
                            return Err("Clip bounce cancelled".into());
                        }
                        peaks.push(0.0_f32);
                    }
                    let peak = peaks.last_mut().unwrap();
                    *peak = peak.max(sample.map_err(|error| error.to_string())?.abs());
                }
                prepared.content = model::ClipContent::Audio {
                    path: relative,
                    peaks,
                    source_duration_seconds,
                };
                Ok(prepared)
            })();
            let _ = tx.send(JobResult::Bounce(directory, result));
        });
    }

    pub(super) fn finish_clip_bounce(
        &mut self,
        directory: PathBuf,
        result: Result<PreparedBounce, String>,
    ) {
        let cancelled = self
            .export_cancellation
            .take()
            .is_some_and(|cancel| cancel.load(Ordering::Acquire));
        self.export_progress = None;
        self.export_running = false;
        if cancelled {
            self.message = "Clip bounce cancelled".into();
            return;
        }
        self.message = self
            .apply_clip_bounce(directory, result)
            .unwrap_or_else(|error| error);
    }

    fn apply_clip_bounce(
        &mut self,
        directory: PathBuf,
        result: Result<PreparedBounce, String>,
    ) -> Result<String, String> {
        let mut result = result?;
        if self.ui.project.id != result.project
            || directory != self.directory
            || self.closing
            || !BounceRequest::new(&self.ui.project, result.clip)
                .is_ok_and(|current| current.signature == result.signature)
        {
            return Err("The source changed while bouncing. Bounce the current clip again.".into());
        }
        let mut project = self.ui.project.clone();
        let track_id = project.add_track(TrackKind::Audio);
        let model::ClipContent::Audio {
            source_duration_seconds,
            ..
        } = &result.content
        else {
            unreachable!()
        };
        let length_beats =
            project.advance_beats(result.start_beat, *source_duration_seconds) - result.start_beat;
        let track = project.find_track_mut(track_id).unwrap();
        track.name = format!("{} · Bounce", result.name);
        track.muted = true;
        let clip_id = Uuid::new_v4();
        track.clips.push(model::Clip {
            id: clip_id,
            name: track.name.clone(),
            start_beat: result.start_beat,
            length_beats,
            source_offset_beats: 0.0,
            locked: false,
            source_clip: Some(result.clip),
            content: result.content.clone(),
            audio_edit: Default::default(),
            warp_source: None,
            midi_controls: Vec::new(),
        });
        project.validate()?;
        self.ui.checkpoint();
        self.ui.project = project;
        self.ui.select_clip(clip_id);
        self.ui.project_changed();
        self.sync_needed = true;
        result.asset.take();
        Ok("Bounce added on a muted audio track. Unmute it to play the printed clip.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounce_isolates_the_clip_and_preserves_sidechain_sources_without_mixing_them() {
        use noctave_lab::effects::{AudioEffect, EffectKind};
        let mut project = Project::new();
        let track = project.add_track(TrackKind::Audio);
        let key = project.add_track(TrackKind::Audio);
        let unrelated = project.add_track(TrackKind::Midi);
        let clip = model::Clip {
            id: Uuid::new_v4(),
            name: "Guitar take".into(),
            start_beat: 2.0,
            length_beats: 4.0,
            source_offset_beats: 0.0,
            locked: true,
            source_clip: None,
            audio_edit: Default::default(),
            warp_source: None,
            midi_controls: Vec::new(),
            content: model::ClipContent::Audio {
                path: "guitar.wav".into(),
                peaks: Vec::new(),
                source_duration_seconds: 2.0,
            },
        };
        let compressor = AudioEffect::new(EffectKind::Compressor);
        let target = routing::EffectTarget {
            node: MixerNode::Track(track),
            effect: compressor.id,
        };
        let source = project.find_track_mut(track).unwrap();
        source.clips.push(clip.clone());
        source.effects.push(compressor);
        project
            .master_effects
            .push(AudioEffect::new(EffectKind::Limiter));
        routing::set_sidechain(
            &mut project,
            routing::SidechainRoute::new(MixerNode::Track(key), target),
        )
        .unwrap();
        let request = BounceRequest::new(&project, clip.id).unwrap();
        assert_eq!([request.start, request.end], [2.0, 6.0]);
        assert!(request.project.find_track(unrelated).is_none());
        assert!(request.project.master_effects.is_empty());
        assert_eq!(request.project.routing.sidechains.len(), 1);
        assert_eq!(
            request.project.routing.track_route(key).unwrap().output,
            RoutingDestination::None
        );
        assert!(project.find_clip(clip.id).unwrap().locked);
        assert_eq!(
            BounceRequest::new(&project, clip.id).unwrap().signature,
            request.signature
        );
    }
}
