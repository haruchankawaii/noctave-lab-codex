//! Control and preparation of insert owners, outside audio block processing.
use super::{AudioRack, EngineEvent, Renderer};
use crate::effects::EffectSettings;
use crate::routing::{EffectTarget, MixerNode};

/// Collected before any rack is updated or removed. Adoption must happen on
/// each destination rack before its ordinary update, including shared MT lanes.
#[derive(Default)]
pub(super) struct EffectTransfers {
    entries: Vec<(MixerNode, super::audio_effects::RackTransfer)>,
}

impl EffectTransfers {
    pub(super) fn adopt(&mut self, node: MixerNode, rack: &mut AudioRack) -> Result<(), String> {
        while let Some(index) = self
            .entries
            .iter()
            .position(|(destination, _)| *destination == node)
        {
            let (_, transfer) = self.entries.remove(index);
            rack.adopt_external(transfer)?;
        }
        Ok(())
    }
}

impl Renderer {
    pub(super) fn audible_source_nodes(&self) -> Vec<bool> {
        if let Some(routing) = &self.routing {
            return routing.audible_nodes();
        }
        let solo = self.tracks.iter().any(|track| track.track.solo);
        self.tracks.iter().map(|track| !track.track.muted && (!solo || track.track.solo)).collect()
    }

    /// Only an unambiguous same-project relocation can transfer an owner.
    /// Equal per-rack IDs alone are insufficient: a class/path match and actual
    /// removal from the old rack plus insertion into the new rack are required.
    pub(super) fn collect_effect_transfers(
        &mut self,
        next: &crate::model::Project,
        directory: &std::path::Path,
    ) -> EffectTransfers {
        fn locations(
            project: &crate::model::Project,
        ) -> Vec<(EffectTarget, &crate::model::PluginRef)> {
            project
                .tracks
                .iter()
                .map(|track| MixerNode::Track(track.id))
                .chain(
                    project
                        .routing
                        .buses
                        .iter()
                        .map(|bus| MixerNode::Bus(bus.id)),
                )
                .chain(std::iter::once(MixerNode::Master))
                .flat_map(|node| {
                    crate::routing::effect_chain(project, node)
                        .unwrap_or_default()
                        .iter()
                        .filter_map(move |effect| match &effect.settings {
                            EffectSettings::Vst3 { plugin } => Some((
                                EffectTarget {
                                    node,
                                    effect: effect.id,
                                },
                                plugin,
                            )),
                            _ => None,
                        })
                })
                .collect()
        }
        fn resolved(directory: &std::path::Path, path: &str) -> std::path::PathBuf {
            let path = std::path::Path::new(path);
            if path.is_absolute() {
                path.to_owned()
            } else {
                directory.join(path)
            }
        }
        let mut transfers = EffectTransfers {
            entries: Vec::new(),
        };
        if self.project.id != next.id {
            return transfers;
        }
        let old = locations(&self.project);
        let new = locations(next);
        let mut candidates = Vec::new();
        for (source, plugin) in &old {
            if old
                .iter()
                .filter(|(target, _)| target.effect == source.effect)
                .count()
                != 1
            {
                continue;
            }
            let mut destinations = new
                .iter()
                .filter(|(target, _)| target.effect == source.effect);
            let Some((destination, replacement)) = destinations.next() else {
                continue;
            };
            if destinations.next().is_some() || destination.node == source.node {
                continue;
            }
            let old_still_contains_id = crate::routing::effect_chain(next, source.node)
                .unwrap_or_default()
                .iter()
                .any(|effect| effect.id == source.effect);
            let destination_preexisted =
                crate::routing::effect_chain(&self.project, destination.node)
                    .unwrap_or_default()
                    .iter()
                    .any(|effect| effect.id == source.effect);
            let path = resolved(&self.project_directory, &plugin.path);
            if old_still_contains_id
                || destination_preexisted
                || !plugin.class_id.eq_ignore_ascii_case(&replacement.class_id)
                || path != resolved(directory, &replacement.path)
            {
                continue;
            }
            candidates.push((*source, *destination, path, plugin.class_id.clone()));
        }
        for (source, destination, path, class_id) in candidates {
            if let Some(rack) = self.effect_rack_mut(source.node)
                && let Some(transfer) = rack.take_external(source.effect, &path, &class_id)
            {
                transfers.entries.push((destination.node, transfer));
            }
        }
        transfers
    }
}

impl Renderer {
    pub(super) fn effect_rack(&self, node: MixerNode) -> Option<&AudioRack> {
        match node {
            MixerNode::Master => Some(&self.master_effects),
            MixerNode::Bus(id) => self
                .bus_effects
                .iter()
                .find(|(bus, _)| *bus == id)
                .map(|(_, rack)| rack),
            MixerNode::Track(id) => {
                for track in &self.tracks {
                    if let Some(mixer) = &track.drum_audio
                        && let Some(route) = mixer.routes.iter().find(|route| route.lane == id)
                    {
                        return Some(&route.effects);
                    }
                }
                self.tracks
                    .iter()
                    .find(|track| track.track.id == id)
                    .map(|track| &track.effects)
            }
        }
    }

    pub(super) fn effect_rack_mut(&mut self, node: MixerNode) -> Option<&mut AudioRack> {
        match node {
            MixerNode::Master => Some(&mut self.master_effects),
            MixerNode::Bus(id) => self
                .bus_effects
                .iter_mut()
                .find(|(bus, _)| *bus == id)
                .map(|(_, rack)| rack),
            MixerNode::Track(id) => {
                let shared = self.tracks.iter().enumerate().find_map(|(index, track)| {
                    track.drum_audio.as_ref().and_then(|mixer| {
                        mixer
                            .routes
                            .iter()
                            .position(|route| route.lane == id)
                            .map(|route| (index, route))
                    })
                });
                if let Some((track, route)) = shared {
                    return Some(
                        &mut self.tracks[track].drum_audio.as_mut().unwrap().routes[route].effects,
                    );
                }
                self.tracks
                    .iter_mut()
                    .find(|track| track.track.id == id)
                    .map(|track| &mut track.effects)
            }
        }
    }

    pub(super) fn effect_targets(&self) -> Vec<EffectTarget> {
        let nodes = self
            .project
            .tracks
            .iter()
            .map(|track| MixerNode::Track(track.id))
            .chain(
                self.project
                    .routing
                    .buses
                    .iter()
                    .map(|bus| MixerNode::Bus(bus.id)),
            )
            .chain(std::iter::once(MixerNode::Master));
        nodes
            .flat_map(|node| {
                crate::routing::effect_chain(&self.project, node)
                    .unwrap_or_default()
                    .iter()
                    .filter(move |effect| {
                        matches!(effect.settings, EffectSettings::Vst3 { .. })
                            && (effect.enabled
                                || self
                                    .effect_rack(node)
                                    .and_then(|rack| rack.plugin(effect.id))
                                    .is_some())
                    })
                    .map(move |effect| EffectTarget {
                        node,
                        effect: effect.id,
                    })
            })
            .collect()
    }

    pub(super) fn mark_effect_saved_state(&mut self, target: EffectTarget, state: Vec<u8>) -> bool {
        let Some(rack) = self.effect_rack_mut(target.node) else {
            return false;
        };
        if !rack.mark_saved_state(target.effect, state.clone()) {
            return false;
        }
        fn acknowledge(project: &mut crate::model::Project, target: EffectTarget, state: &[u8]) {
            let chain = match target.node {
                MixerNode::Master => Some(&mut project.master_effects),
                MixerNode::Track(id) => project.find_track_mut(id).map(|track| &mut track.effects),
                MixerNode::Bus(id) => project.routing.find_bus_mut(id).map(|bus| &mut bus.effects),
            };
            if let Some(effect) =
                chain.and_then(|chain| chain.iter_mut().find(|effect| effect.id == target.effect))
                && let EffectSettings::Vst3 { plugin } = &mut effect.settings
            {
                plugin.state = state.to_vec();
                plugin.parameters.clear();
            }
        }
        acknowledge(&mut self.project, target, &state);
        acknowledge(&mut self.effective_project, target, &state);
        if let MixerNode::Track(id) = target.node
            && let Some(track) = self.tracks.iter_mut().find(|track| track.track.id == id)
            && let Some(effect) = track
                .track
                .effects
                .iter_mut()
                .find(|effect| effect.id == target.effect)
            && let EffectSettings::Vst3 { plugin } = &mut effect.settings
        {
            plugin.state = state;
            plugin.parameters.clear();
        }
        true
    }

    pub(super) fn poll_effects(&mut self) {
        let mut changed = false;
        for track in &mut self.tracks {
            let before = track.effects.latency_frames();
            self.instrument_events.extend(
                track
                    .effects
                    .poll_loads()
                    .into_iter()
                    .map(EngineEvent::Message),
            );
            changed |= before != track.effects.latency_frames();
            if let Some(mixer) = &mut track.drum_audio {
                for route in &mut mixer.routes {
                    self.instrument_events.extend(
                        route
                            .effects
                            .poll_loads()
                            .into_iter()
                            .map(EngineEvent::Message),
                    );
                }
                let before = mixer.latency;
                mixer.refresh_latency();
                changed |= before != mixer.latency;
            }
        }
        for (_, rack) in &mut self.bus_effects {
            let before = rack.latency_frames();
            self.instrument_events
                .extend(rack.poll_loads().into_iter().map(EngineEvent::Message));
            changed |= before != rack.latency_frames();
        }
        let before = self.master_effects.latency_frames();
        self.instrument_events.extend(
            self.master_effects
                .poll_loads()
                .into_iter()
                .map(EngineEvent::Message),
        );
        changed |= before != self.master_effects.latency_frames();
        if changed && let Err(error) = self.update_latency_compensation(false) {
            self.playing = false;
            self.instrument_events.push(EngineEvent::Message(error));
        }
    }
}
