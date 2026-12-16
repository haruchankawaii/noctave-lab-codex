//! Persistent mixer routing and control-path graph compilation.
//!
//! Source tracks remain ordinary arrangement tracks. Buses contain no clips or
//! instruments, and a send copies audio without changing the source output.
use crate::effects::{AudioEffect, EffectSettings};
use crate::model::Project;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap, HashSet};
use uuid::Uuid;

pub const MAX_BUSES: usize = 32;
pub const MAX_SENDS_PER_NODE: usize = 16;
pub const MAX_TRACK_ROUTES: usize = 4096;
pub const MAX_SIDECHAINS: usize = 128;
pub const MAX_VST_EFFECTS: usize = 32;
pub const MAX_INSTRUMENT_OUTPUTS: usize = 64;

pub fn vst_effect_count(project: &Project) -> usize {
    project
        .tracks
        .iter()
        .flat_map(|track| &track.effects)
        .chain(project.routing.buses.iter().flat_map(|bus| &bus.effects))
        .chain(&project.master_effects)
        .filter(|effect| matches!(effect.settings, EffectSettings::Vst3 { .. }))
        .count()
}

pub fn has_vst_effects(project: &Project) -> bool {
    vst_effect_count(project) != 0
}

fn unity() -> f32 {
    1.0
}
fn enabled() -> bool {
    true
}

/// A rack owner. The master is a destination and never a sidechain source.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MixerNode {
    Track(Uuid),
    Bus(Uuid),
    Master,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RoutingDestination {
    #[default]
    Master,
    Bus(Uuid),
    /// A source can feed sends or a detector while its main output is silent.
    None,
}

/// Both taps follow the insert rack. Pre-fader precedes gain and pan; post-
/// fader follows them. Source mute/solo eligibility gates both taps.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SendTap {
    PreFader,
    #[default]
    PostFader,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MixerSend {
    pub id: Uuid,
    pub bus: Uuid,
    #[serde(default = "unity")]
    pub gain: f32,
    #[serde(default)]
    pub tap: SendTap,
    #[serde(default = "enabled")]
    pub enabled: bool,
}

impl MixerSend {
    pub fn new(bus: Uuid) -> Self {
        Self {
            id: Uuid::new_v4(),
            bus,
            gain: 0.25,
            tap: SendTap::PostFader,
            enabled: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrackRoute {
    pub track: Uuid,
    #[serde(default)]
    pub output: RoutingDestination,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sends: Vec<MixerSend>,
}

impl TrackRoute {
    pub fn new(track: Uuid) -> Self {
        Self {
            track,
            output: RoutingDestination::Master,
            sends: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MixerBus {
    pub id: Uuid,
    pub name: String,
    #[serde(default)]
    pub output: RoutingDestination,
    #[serde(default = "unity")]
    pub gain: f32,
    #[serde(default)]
    pub pan: f32,
    #[serde(default)]
    pub muted: bool,
    #[serde(default)]
    pub solo: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<AudioEffect>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sends: Vec<MixerSend>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub automation: Vec<crate::automation::AutomationLane>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instrument_input: Option<InstrumentOutput>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct InstrumentOutput {
    pub track: Uuid,
    /// Zero-based VST3 bus index. Bus zero remains on the source track.
    pub index: usize,
}

impl MixerBus {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            id: Uuid::new_v4(),
            name: name.into(),
            output: RoutingDestination::Master,
            gain: 1.0,
            pan: 0.0,
            muted: false,
            solo: false,
            effects: Vec::new(),
            sends: Vec::new(),
            automation: Vec::new(),
            instrument_input: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct EffectTarget {
    pub node: MixerNode,
    pub effect: Uuid,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SidechainRoute {
    pub id: Uuid,
    pub source: MixerNode,
    pub target: EffectTarget,
    #[serde(default)]
    pub tap: SendTap,
    #[serde(default = "unity")]
    pub gain: f32,
    #[serde(default = "enabled")]
    pub enabled: bool,
}

impl SidechainRoute {
    pub fn new(source: MixerNode, target: EffectTarget) -> Self {
        Self {
            id: Uuid::new_v4(),
            source,
            target,
            tap: SendTap::PostFader,
            gain: 1.0,
            enabled: true,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MixerRouting {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub buses: Vec<MixerBus>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub track_routes: Vec<TrackRoute>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sidechains: Vec<SidechainRoute>,
}

impl MixerRouting {
    pub fn is_empty(&self) -> bool {
        self.buses.is_empty() && self.track_routes.is_empty() && self.sidechains.is_empty()
    }

    pub fn find_bus(&self, id: Uuid) -> Option<&MixerBus> {
        self.buses.iter().find(|bus| bus.id == id)
    }

    pub fn find_bus_mut(&mut self, id: Uuid) -> Option<&mut MixerBus> {
        self.buses.iter_mut().find(|bus| bus.id == id)
    }

    pub fn track_route(&self, track: Uuid) -> Option<&TrackRoute> {
        self.track_routes.iter().find(|route| route.track == track)
    }

    pub fn track_route_mut_or_default(&mut self, track: Uuid) -> &mut TrackRoute {
        if let Some(index) = self
            .track_routes
            .iter()
            .position(|route| route.track == track)
        {
            return &mut self.track_routes[index];
        }
        self.track_routes.push(TrackRoute::new(track));
        self.track_routes.last_mut().unwrap()
    }

    pub fn route_mut_or_default(&mut self, track: Uuid) -> &mut TrackRoute {
        self.track_route_mut_or_default(track)
    }

    pub fn output(&self, node: MixerNode) -> Option<RoutingDestination> {
        match node {
            MixerNode::Track(id) => Some(
                self.track_route(id)
                    .map_or(RoutingDestination::Master, |route| route.output),
            ),
            MixerNode::Bus(id) => self.find_bus(id).map(|bus| bus.output),
            MixerNode::Master => None,
        }
    }

    pub fn sends(&self, node: MixerNode) -> &[MixerSend] {
        match node {
            MixerNode::Track(id) => self.track_route(id).map_or(&[], |route| &route.sends),
            MixerNode::Bus(id) => self.find_bus(id).map_or(&[], |bus| &bus.sends),
            MixerNode::Master => &[],
        }
    }

    /// Called after structural track deletion, before validating its transaction.
    pub fn prune_missing_tracks(&mut self, tracks: &HashSet<Uuid>) {
        self.track_routes
            .retain(|route| tracks.contains(&route.track));
        self.sidechains.retain(|route| {
            !matches!(route.source, MixerNode::Track(id) if !tracks.contains(&id))
                && !matches!(route.target.node, MixerNode::Track(id) if !tracks.contains(&id))
        });
        for bus in &mut self.buses {
            if bus.instrument_input.is_some_and(|source| !tracks.contains(&source.track)) {
                bus.instrument_input = None;
            }
        }
    }

    pub fn has_instrument_outputs(&self, track: Uuid) -> bool {
        self.buses.iter().any(|bus| bus.instrument_input.is_some_and(|source| source.track == track))
    }

    pub(crate) fn instrument_outputs(&self, track: Uuid) -> Vec<usize> {
        let mut outputs: Vec<_> = self.buses.iter().filter_map(|bus| {
            bus.instrument_input.filter(|source| source.track == track).map(|source| source.index)
        }).collect();
        outputs.sort_unstable();
        outputs
    }

    pub fn disconnect_instrument_outputs(&mut self, track: Uuid) {
        for bus in &mut self.buses {
            if bus.instrument_input.is_some_and(|source| source.track == track) {
                bus.instrument_input = None;
            }
        }
    }
}

/// Retain live bus/FX ownership while auditioning one existing instrument.
/// Deleting buses here would cause the shared renderer to discard plug-in
/// instances and their unsaved editor state. All edits affect a caller's clone.
pub fn isolate_audition(project: &mut Project, track: Uuid) {
    for bus in &mut project.routing.buses {
        bus.muted = true;
        bus.solo = false;
    }
    project.routing.sidechains.clear();
    if let Some(route) = project
        .routing
        .track_routes
        .iter_mut()
        .find(|route| route.track == track)
    {
        route.output = RoutingDestination::Master;
        route.sends.clear();
    }
}

#[derive(Clone, Debug)]
pub struct CompiledSend {
    pub id: Uuid,
    pub destination: usize,
    pub gain: f32,
    pub tap: SendTap,
    pub enabled: bool,
    pub instrument_output: Option<usize>,
}

#[derive(Clone, Debug, Default)]
pub struct CompiledRoute {
    pub output: Option<usize>,
    pub sends: Vec<CompiledSend>,
}

#[derive(Clone, Debug)]
pub struct CompiledSidechain {
    pub id: Uuid,
    pub source: usize,
    pub target: usize,
    pub effect: Uuid,
    pub tap: SendTap,
    pub gain: f32,
    pub enabled: bool,
}

/// Track indices follow the original project order, then buses, then master.
/// All allocations and graph validation happen outside the render callback.
#[derive(Clone, Debug)]
pub struct CompiledRouting {
    pub nodes: Vec<MixerNode>,
    pub order: Vec<usize>,
    pub routes: Vec<CompiledRoute>,
    pub sidechains: Vec<CompiledSidechain>,
    pub master: usize,
    pub track_count: usize,
    indices: HashMap<MixerNode, usize>,
}

impl CompiledRouting {
    pub fn node_index(&self, node: MixerNode) -> Option<usize> {
        self.indices.get(&node).copied()
    }
}

fn finite_gain(value: f32, limit: f32, label: &str) -> Result<(), String> {
    if !value.is_finite() || !(0.0..=limit).contains(&value) {
        return Err(format!("{label} must be finite and between 0 and {limit}"));
    }
    Ok(())
}

fn owned_lane(project: &Project, node: MixerNode) -> bool {
    matches!(node, MixerNode::Track(id) if crate::external_drum_rack::shared_lane_source(project, id).is_some())
}

fn reject_owned_lane(project: &Project, node: MixerNode) -> Result<(), String> {
    if owned_lane(project, node) {
        return Err("Shared drum MIDI lanes are mixed by their instrument group; route the parent drum track instead".into());
    }
    Ok(())
}

pub fn effect_chain(project: &Project, node: MixerNode) -> Option<&[AudioEffect]> {
    match node {
        MixerNode::Track(id) => project.find_track(id).map(|track| track.effects.as_slice()),
        MixerNode::Bus(id) => project
            .routing
            .find_bus(id)
            .map(|bus| bus.effects.as_slice()),
        MixerNode::Master => Some(&project.master_effects),
    }
}

/// Compiles both audible and detector dependencies. Even disabled connections
/// participate so enabling an existing connection can never introduce feedback.
pub fn compile(project: &Project) -> Result<CompiledRouting, String> {
    let routing = &project.routing;
    let vst_count = vst_effect_count(project);
    if vst_count > MAX_VST_EFFECTS {
        return Err(format!(
            "A project supports up to {MAX_VST_EFFECTS} VST3 effects across all mixer racks"
        ));
    }
    if (!routing.is_empty() || vst_count != 0) && project.tracks.len() > MAX_TRACK_ROUTES {
        return Err(format!(
            "Mixer routing supports up to {MAX_TRACK_ROUTES} source tracks"
        ));
    }
    if routing.buses.len() > MAX_BUSES {
        return Err(format!("Mixer supports up to {MAX_BUSES} buses"));
    }
    if routing.track_routes.len() > MAX_TRACK_ROUTES {
        return Err(format!(
            "Mixer supports up to {MAX_TRACK_ROUTES} explicit track routes"
        ));
    }
    if routing.sidechains.len() > MAX_SIDECHAINS {
        return Err(format!(
            "Mixer supports up to {MAX_SIDECHAINS} sidechain connections"
        ));
    }
    let mut identities = HashSet::new();
    identities.insert(project.id);
    for id in project
        .tempo_map
        .iter()
        .map(|point| point.id)
        .chain(project.tracks.iter().map(|track| track.id))
        .chain(
            project
                .tracks
                .iter()
                .flat_map(|track| track.clips.iter().map(|clip| clip.id)),
        )
        .chain(project.sections.iter().map(|section| section.id))
        .chain(project.harmony.iter().map(|chord| chord.id))
    {
        if !identities.insert(id) {
            return Err("Duplicate project object identifier while compiling mixer routing".into());
        }
    }
    let mut nodes: Vec<_> = project
        .tracks
        .iter()
        .map(|track| MixerNode::Track(track.id))
        .collect();
    for bus in &routing.buses {
        if !identities.insert(bus.id) {
            return Err("Duplicate mixer bus or project object identifier".into());
        }
        if bus.name.trim().is_empty() || bus.name.chars().count() > 80 {
            return Err("A mixer bus needs a name of 1–80 characters".into());
        }
        finite_gain(bus.gain, 16.0, "Bus gain")?;
        if !bus.pan.is_finite() || !(-1.0..=1.0).contains(&bus.pan) {
            return Err("Bus pan must be between -1 and 1".into());
        }
        crate::effects::validate_chain(&bus.effects)?;
        nodes.push(MixerNode::Bus(bus.id));
    }
    let master = nodes.len();
    nodes.push(MixerNode::Master);
    let indices: HashMap<_, _> = nodes
        .iter()
        .copied()
        .enumerate()
        .map(|(i, node)| (node, i))
        .collect();
    let mut graph: Vec<HashSet<usize>> = vec![HashSet::new(); nodes.len()];
    let mut routes = vec![CompiledRoute::default(); nodes.len()];
    let mut routed_tracks = HashSet::new();
    for route in &routing.track_routes {
        if !routed_tracks.insert(route.track) {
            return Err("A track has duplicate mixer route records".into());
        }
        let node = MixerNode::Track(route.track);
        if !indices.contains_key(&node) {
            return Err("Mixer route refers to a missing track".into());
        }
        reject_owned_lane(project, node)?;
    }
    for (index, &node) in nodes.iter().enumerate().take(master) {
        let destination = routing.output(node).ok_or("Mixer bus no longer exists")?;
        let output = match destination {
            RoutingDestination::Master => Some(master),
            RoutingDestination::Bus(id) => Some(
                *indices
                    .get(&MixerNode::Bus(id))
                    .ok_or("Mixer output refers to a missing bus")?,
            ),
            RoutingDestination::None => None,
        };
        if let Some(output) = output {
            graph[index].insert(output);
        }
        let sends = routing.sends(node);
        if sends.len() > MAX_SENDS_PER_NODE {
            return Err(format!(
                "A mixer source supports up to {MAX_SENDS_PER_NODE} sends"
            ));
        }
        let mut destinations = HashSet::new();
        let mut compiled_sends = Vec::with_capacity(sends.len());
        for send in sends {
            if !identities.insert(send.id) {
                return Err("Duplicate mixer send or project object identifier".into());
            }
            if !destinations.insert(send.bus) {
                return Err("A mixer source has duplicate sends to the same bus".into());
            }
            finite_gain(send.gain, 4.0, "Send gain")?;
            let destination = *indices
                .get(&MixerNode::Bus(send.bus))
                .ok_or("Mixer send refers to a missing bus")?;
            graph[index].insert(destination);
            compiled_sends.push(CompiledSend {
                id: send.id,
                destination,
                gain: send.gain,
                tap: send.tap,
                enabled: send.enabled,
                instrument_output: None,
            });
        }
        routes[index] = CompiledRoute {
            output,
            sends: compiled_sends,
        };
    }
    let mut instrument_inputs = HashSet::new();
    for bus in &routing.buses {
        let Some(source) = bus.instrument_input else { continue };
        if source.index == 0 || source.index >= MAX_INSTRUMENT_OUTPUTS || !instrument_inputs.insert(source) {
            return Err("Invalid or duplicate VST3 instrument output binding".into());
        }
        let track = project.find_track(source.track).ok_or("Instrument output refers to a missing track")?;
        // A saved strip may outlive an instrument. Its controls stay editable.
        if track.plugin.is_none() || crate::external_drum_rack::is_mt_track(track) {
            continue;
        }
        let index = indices[&MixerNode::Track(source.track)];
        let destination = indices[&MixerNode::Bus(bus.id)];
        graph[index].insert(destination);
        routes[index].sends.push(CompiledSend {
            id: bus.id,
            destination,
            gain: 1.0,
            tap: SendTap::PreFader,
            enabled: true,
            instrument_output: Some(source.index),
        });
    }
    let mut targets = HashSet::new();
    let mut sidechains = Vec::with_capacity(routing.sidechains.len());
    for key in &routing.sidechains {
        if !identities.insert(key.id) {
            return Err("Duplicate sidechain or project object identifier".into());
        }
        if key.source == MixerNode::Master {
            return Err("The master cannot be a sidechain source".into());
        }
        reject_owned_lane(project, key.source)?;
        reject_owned_lane(project, key.target.node)?;
        let source = *indices
            .get(&key.source)
            .ok_or("Sidechain source no longer exists")?;
        let target = *indices
            .get(&key.target.node)
            .ok_or("Sidechain target no longer exists")?;
        if !targets.insert(key.target) {
            return Err("An effect can receive only one sidechain source".into());
        }
        finite_gain(key.gain, 4.0, "Sidechain gain")?;
        let effect = effect_chain(project, key.target.node)
            .and_then(|chain| chain.iter().find(|effect| effect.id == key.target.effect))
            .ok_or("Sidechain target effect no longer exists")?;
        if !matches!(
            effect.settings,
            EffectSettings::Compressor { .. } | EffectSettings::BusCompressor { .. } | EffectSettings::DynamicEq { .. } | EffectSettings::Vst3 { .. }
        ) {
            return Err(
                "Sidechains require a compressor or a VST3 effect with a sidechain input".into(),
            );
        }
        graph[source].insert(target);
        sidechains.push(CompiledSidechain {
            id: key.id,
            source,
            target,
            effect: key.target.effect,
            tap: key.tap,
            gain: key.gain,
            enabled: key.enabled,
        });
    }
    let mut incoming = vec![0usize; nodes.len()];
    for edges in &graph {
        for &target in edges {
            incoming[target] += 1;
        }
    }
    let mut ready: BTreeSet<usize> = incoming
        .iter()
        .enumerate()
        .filter_map(|(index, &count)| (count == 0).then_some(index))
        .collect();
    let mut order = Vec::with_capacity(nodes.len());
    while let Some(index) = ready.pop_first() {
        order.push(index);
        for &target in &graph[index] {
            incoming[target] -= 1;
            if incoming[target] == 0 {
                ready.insert(target);
            }
        }
    }
    if order.len() != nodes.len() {
        return Err(
            "Mixer routing would create feedback through an output, send or sidechain".into(),
        );
    }
    Ok(CompiledRouting {
        nodes,
        order,
        routes,
        sidechains,
        master,
        track_count: project.tracks.len(),
        indices,
    })
}

fn transaction<T>(
    project: &mut Project,
    edit: impl FnOnce(&mut Project) -> Result<T, String>,
) -> Result<T, String> {
    let mut candidate = project.clone();
    let value = edit(&mut candidate)?;
    candidate.version = candidate
        .version
        .max(crate::model::MIXER_ROUTING_PROJECT_VERSION);
    candidate.validate()?;
    *project = candidate;
    Ok(value)
}

pub fn add_bus(project: &mut Project, name: impl Into<String>) -> Result<Uuid, String> {
    let name = name.into();
    transaction(project, |candidate| {
        let bus = MixerBus::new(name.trim());
        let id = bus.id;
        candidate.routing.buses.push(bus);
        Ok(id)
    })
}

pub fn route_instrument_output(
    project: &mut Project,
    source: InstrumentOutput,
    destination: Option<Uuid>,
    new_bus: Option<&str>,
) -> Result<(), String> {
    let previous_outputs = project.routing.instrument_outputs(source.track);
    transaction(project, |candidate| {
        let track = candidate.find_track(source.track).ok_or("Instrument track no longer exists")?;
        if track.plugin.is_none() || crate::external_drum_rack::is_mt_track(track) {
            return Err("Choose a VST3 instrument with assignable audio outputs".into());
        }
        for bus in &mut candidate.routing.buses {
            if bus.instrument_input == Some(source) {
                bus.instrument_input = None;
            }
        }
        if let Some(name) = new_bus {
            let mut bus = MixerBus::new(name);
            bus.instrument_input = Some(source);
            candidate.routing.buses.push(bus);
        } else if let Some(id) = destination {
            let bus = candidate.routing.find_bus_mut(id).ok_or("Mixer bus no longer exists")?;
            if bus.instrument_input.is_some() {
                return Err("This mixer bus already receives another VST3 output".into());
            }
            bus.instrument_input = Some(source);
        }
        if candidate.routing.instrument_outputs(source.track) != previous_outputs {
            let track = candidate.find_track_mut(source.track).unwrap();
            track.render_cache = None;
            track.region_caches.clear();
        }
        Ok(())
    })
}

pub fn remove_bus(project: &mut Project, id: Uuid) -> Result<(), String> {
    transaction(project, |candidate| {
        let bus = candidate.routing.find_bus(id).ok_or("Mixer bus no longer exists")?;
        if let Some(source) = bus.instrument_input
            && let Some(track) = candidate.find_track_mut(source.track)
        {
            track.render_cache = None;
        }
        candidate.routing.buses.retain(|bus| bus.id != id);
        for route in &mut candidate.routing.track_routes {
            if route.output == RoutingDestination::Bus(id) {
                route.output = RoutingDestination::Master;
            }
            route.sends.retain(|send| send.bus != id);
        }
        for bus in &mut candidate.routing.buses {
            if bus.output == RoutingDestination::Bus(id) {
                bus.output = RoutingDestination::Master;
            }
            bus.sends.retain(|send| send.bus != id);
        }
        candidate.routing.sidechains.retain(|key| {
            key.source != MixerNode::Bus(id) && key.target.node != MixerNode::Bus(id)
        });
        for track in &mut candidate.tracks {
            track.automation.retain(|lane| {
                !matches!(lane.target, crate::automation::AutomationTarget::Send { bus } if bus == id)
            });
        }
        for bus in &mut candidate.routing.buses {
            bus.automation.retain(|lane| {
                !matches!(lane.target, crate::automation::AutomationTarget::Send { bus } if bus == id)
            });
        }
        candidate.master_automation.retain(|lane| {
            !matches!(lane.target, crate::automation::AutomationTarget::Send { bus } if bus == id)
        });
        Ok(())
    })
}

pub fn set_track_output(
    project: &mut Project,
    track: Uuid,
    output: RoutingDestination,
) -> Result<(), String> {
    transaction(project, |candidate| {
        candidate
            .find_track(track)
            .ok_or("Mixer track no longer exists")?;
        candidate.routing.track_route_mut_or_default(track).output = output;
        Ok(())
    })
}

pub fn set_bus_output(
    project: &mut Project,
    bus: Uuid,
    output: RoutingDestination,
) -> Result<(), String> {
    transaction(project, |candidate| {
        candidate
            .routing
            .find_bus_mut(bus)
            .ok_or("Mixer bus no longer exists")?
            .output = output;
        Ok(())
    })
}

fn sends_mut(project: &mut Project, node: MixerNode) -> Result<&mut Vec<MixerSend>, String> {
    match node {
        MixerNode::Track(id) => {
            project
                .find_track(id)
                .ok_or("Mixer track no longer exists")?;
            Ok(&mut project.routing.track_route_mut_or_default(id).sends)
        }
        MixerNode::Bus(id) => Ok(&mut project
            .routing
            .find_bus_mut(id)
            .ok_or("Mixer bus no longer exists")?
            .sends),
        MixerNode::Master => Err("The master cannot create sends".into()),
    }
}

pub fn add_send(project: &mut Project, source: MixerNode, bus: Uuid) -> Result<Uuid, String> {
    transaction(project, |candidate| {
        let send = MixerSend::new(bus);
        let id = send.id;
        sends_mut(candidate, source)?.push(send);
        Ok(id)
    })
}

pub fn remove_send(project: &mut Project, source: MixerNode, id: Uuid) -> Result<(), String> {
    transaction(project, |candidate| {
        let sends = sends_mut(candidate, source)?;
        let index = sends
            .iter()
            .position(|send| send.id == id)
            .ok_or("Mixer send no longer exists")?;
        sends.remove(index);
        Ok(())
    })
}

pub fn set_sidechain(project: &mut Project, route: SidechainRoute) -> Result<(), String> {
    transaction(project, |candidate| {
        if let Some(existing) = candidate
            .routing
            .sidechains
            .iter_mut()
            .find(|key| key.id == route.id)
        {
            *existing = route;
        } else {
            candidate.routing.sidechains.push(route);
        }
        Ok(())
    })
}

pub fn remove_sidechain(project: &mut Project, id: Uuid) -> Result<(), String> {
    transaction(project, |candidate| {
        let index = candidate
            .routing
            .sidechains
            .iter()
            .position(|key| key.id == id)
            .ok_or("Sidechain no longer exists")?;
        candidate.routing.sidechains.remove(index);
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effects::EffectKind;
    use crate::model::{Clip, ClipContent, Note, PluginRef, TrackKind};

    fn fixture() -> (Project, Uuid, Uuid) {
        let mut project = Project::new();
        let first = project.add_track(TrackKind::Audio);
        let second = project.add_track(TrackKind::Midi);
        project
            .find_track_mut(second)
            .unwrap()
            .clips
            .push(Clip::midi(
                "Source notes",
                4.0,
                4.0,
                vec![Note {
                    pitch: 60,
                    start_beat: 0.0,
                    length_beats: 1.0,
                    velocity: 0.7,
                    string_position: None,
                }],
            ));
        (project, first, second)
    }

    fn compressor(project: &mut Project, node: MixerNode) -> EffectTarget {
        let effect = AudioEffect::new(EffectKind::Compressor);
        let target = EffectTarget {
            node,
            effect: effect.id,
        };
        match node {
            MixerNode::Track(id) => project.find_track_mut(id).unwrap().effects.push(effect),
            MixerNode::Bus(id) => project
                .routing
                .find_bus_mut(id)
                .unwrap()
                .effects
                .push(effect),
            MixerNode::Master => project.master_effects.push(effect),
        }
        target
    }

    fn json(project: &Project) -> Vec<u8> {
        serde_json::to_vec(project).unwrap()
    }

    #[test]
    fn legacy_project_omits_routing_and_compiles_direct_to_master_in_track_order() {
        let (project, first, second) = fixture();
        let value = serde_json::to_value(&project).unwrap();
        assert!(value.get("routing").is_none());
        assert_eq!(project.version, crate::model::PROJECT_VERSION);
        let restored: Project = serde_json::from_value(value).unwrap();
        restored.validate().unwrap();
        assert!(restored.routing.is_empty());
        let compiled = compile(&restored).unwrap();
        assert_eq!(
            compiled.nodes,
            [
                MixerNode::Track(first),
                MixerNode::Track(second),
                MixerNode::Master
            ]
        );
        assert_eq!(compiled.order, [0, 1, 2]);
        assert_eq!(compiled.routes[0].output, Some(2));
        assert_eq!(compiled.routes[1].output, Some(2));
        assert!(compiled.routes.iter().all(|route| route.sends.is_empty()));
    }

    #[test]
    fn audition_isolation_keeps_bus_fx_owners_and_state_without_routing_the_generated_part_through_them()
     {
        let (mut project, key, instrument) = fixture();
        let bus = add_bus(&mut project, "Live edited return").unwrap();
        set_track_output(&mut project, instrument, RoutingDestination::Bus(bus)).unwrap();
        add_send(&mut project, MixerNode::Track(instrument), bus).unwrap();
        let target = compressor(&mut project, MixerNode::Bus(bus));
        set_sidechain(
            &mut project,
            SidechainRoute::new(MixerNode::Track(key), target),
        )
        .unwrap();
        let plugin = AudioEffect::vst3(PluginRef {
            path: "LiveEditedDelay.vst3".into(),
            class_id: "00112233445566778899AABBCCDDEEFF".into(),
            name: "Original FX owner".into(),
            state: vec![5, 9, 3, 1],
            parameters: [(3, 0.37)].into(),
        });
        project
            .routing
            .find_bus_mut(bus)
            .unwrap()
            .effects
            .push(plugin);
        project.routing.find_bus_mut(bus).unwrap().solo = true;
        let before = json(&project);
        let mut isolated = project.clone();
        isolate_audition(&mut isolated, instrument);
        isolated.validate().unwrap();
        let saved = project.routing.find_bus(bus).unwrap();
        let retained = isolated.routing.find_bus(bus).unwrap();
        assert_eq!(retained.id, saved.id);
        assert_eq!(retained.effects, saved.effects);
        assert!(retained.muted && !retained.solo);
        assert!(isolated.routing.sidechains.is_empty());
        let route = isolated.routing.track_route(instrument).unwrap();
        assert_eq!(route.output, RoutingDestination::Master);
        assert!(route.sends.is_empty());
        assert_eq!(json(&project), before);
    }

    #[test]
    fn nested_bus_outputs_and_sends_compile_in_dependency_order_without_reordering_sources() {
        let (mut project, first, second) = fixture();
        let outer = add_bus(&mut project, "Mix group").unwrap();
        let inner = add_bus(&mut project, "Keys group").unwrap();
        let reverb = add_bus(&mut project, "Reverb return").unwrap();
        set_track_output(&mut project, first, RoutingDestination::Bus(inner)).unwrap();
        set_track_output(&mut project, second, RoutingDestination::Bus(inner)).unwrap();
        set_bus_output(&mut project, inner, RoutingDestination::Bus(outer)).unwrap();
        add_send(&mut project, MixerNode::Bus(inner), reverb).unwrap();
        let compiled = compile(&project).unwrap();
        let inner_index = compiled.node_index(MixerNode::Bus(inner)).unwrap();
        let outer_index = compiled.node_index(MixerNode::Bus(outer)).unwrap();
        let return_index = compiled.node_index(MixerNode::Bus(reverb)).unwrap();
        assert_eq!(
            compiled.nodes[0..2],
            [MixerNode::Track(first), MixerNode::Track(second)]
        );
        let position = |index| {
            compiled
                .order
                .iter()
                .position(|&node| node == index)
                .unwrap()
        };
        assert!(position(0) < position(inner_index));
        assert!(position(1) < position(inner_index));
        assert!(position(inner_index) < position(outer_index));
        assert!(position(inner_index) < position(return_index));
        assert_eq!(compiled.order.last(), Some(&compiled.master));
        assert_eq!(compiled.routes[inner_index].output, Some(outer_index));
        assert_eq!(
            compiled.routes[inner_index].sends[0].destination,
            return_index
        );
        assert_eq!(compile(&project).unwrap().order, compiled.order);
    }

    #[test]
    fn feedback_transactions_leave_the_entire_project_unchanged() {
        let (mut project, first, _) = fixture();
        let a = add_bus(&mut project, "A").unwrap();
        let b = add_bus(&mut project, "B").unwrap();
        set_track_output(&mut project, first, RoutingDestination::Bus(a)).unwrap();
        set_bus_output(&mut project, a, RoutingDestination::Bus(b)).unwrap();
        let before = json(&project);
        assert!(
            set_bus_output(&mut project, b, RoutingDestination::Bus(a))
                .unwrap_err()
                .contains("feedback")
        );
        assert_eq!(json(&project), before);
        assert!(add_send(&mut project, MixerNode::Bus(b), a).is_err());
        assert_eq!(json(&project), before);
        assert!(set_bus_output(&mut project, b, RoutingDestination::Bus(b)).is_err());
        assert_eq!(json(&project), before);
    }

    #[test]
    fn disabled_connections_still_reject_cycles() {
        let (mut project, first, _) = fixture();
        let a = add_bus(&mut project, "A").unwrap();
        let b = add_bus(&mut project, "B").unwrap();
        set_bus_output(&mut project, a, RoutingDestination::Bus(b)).unwrap();
        let mut send = MixerSend::new(a);
        send.enabled = false;
        send.gain = 0.0;
        project.routing.find_bus_mut(b).unwrap().sends.push(send);
        assert!(compile(&project).unwrap_err().contains("feedback"));
        project.routing.find_bus_mut(b).unwrap().sends.clear();
        set_track_output(&mut project, first, RoutingDestination::Bus(a)).unwrap();
        let target = compressor(&mut project, MixerNode::Track(first));
        let mut key = SidechainRoute::new(MixerNode::Bus(b), target);
        key.enabled = false;
        project.routing.sidechains.push(key);
        assert!(compile(&project).unwrap_err().contains("feedback"));
    }

    #[test]
    fn sidechain_dependencies_order_cross_track_processing_and_reject_reverse_feedback() {
        let (mut project, first, second) = fixture();
        let bus = add_bus(&mut project, "Music").unwrap();
        let target = compressor(&mut project, MixerNode::Track(first));
        let key = SidechainRoute::new(MixerNode::Track(second), target);
        set_sidechain(&mut project, key).unwrap();
        let compiled = compile(&project).unwrap();
        assert_eq!(compiled.order[0..2], [1, 0]);
        assert_eq!(compiled.sidechains[0].source, 1);
        assert_eq!(compiled.sidechains[0].target, 0);
        let reverse_target = compressor(&mut project, MixerNode::Track(second));
        let before = json(&project);
        assert!(
            set_sidechain(
                &mut project,
                SidechainRoute::new(MixerNode::Track(first), reverse_target)
            )
            .is_err()
        );
        assert_eq!(json(&project), before);
        set_track_output(&mut project, first, RoutingDestination::Bus(bus)).unwrap();
        let before = json(&project);
        assert!(
            set_sidechain(
                &mut project,
                SidechainRoute::new(MixerNode::Bus(bus), target)
            )
            .is_err()
        );
        assert_eq!(json(&project), before);
    }

    #[test]
    fn sidechain_requires_an_existing_supported_effect_and_single_key() {
        let (mut project, first, second) = fixture();
        let bus = add_bus(&mut project, "Return").unwrap();
        let target = compressor(&mut project, MixerNode::Bus(bus));
        let route = SidechainRoute::new(MixerNode::Track(first), target);
        set_sidechain(&mut project, route.clone()).unwrap();
        let before = json(&project);
        assert!(
            set_sidechain(
                &mut project,
                SidechainRoute::new(MixerNode::Track(second), target)
            )
            .is_err()
        );
        assert_eq!(json(&project), before);
        assert!(
            set_sidechain(&mut project, SidechainRoute::new(MixerNode::Master, target)).is_err()
        );
        assert_eq!(json(&project), before);
        remove_sidechain(&mut project, route.id).unwrap();
        let eq = AudioEffect::new(EffectKind::Eq);
        let invalid = EffectTarget {
            node: MixerNode::Bus(bus),
            effect: eq.id,
        };
        project.routing.find_bus_mut(bus).unwrap().effects.push(eq);
        assert!(
            set_sidechain(
                &mut project,
                SidechainRoute::new(MixerNode::Track(first), invalid)
            )
            .unwrap_err()
            .contains("compressor")
        );
        let missing = EffectTarget {
            node: MixerNode::Bus(bus),
            effect: Uuid::new_v4(),
        };
        assert!(
            set_sidechain(
                &mut project,
                SidechainRoute::new(MixerNode::Track(first), missing)
            )
            .unwrap_err()
            .contains("no longer exists")
        );
    }

    #[test]
    fn no_main_output_retains_send_and_detector_dependencies() {
        let (mut project, first, _) = fixture();
        let bus = add_bus(&mut project, "Wet only").unwrap();
        set_track_output(&mut project, first, RoutingDestination::None).unwrap();
        add_send(&mut project, MixerNode::Track(first), bus).unwrap();
        let target = compressor(&mut project, MixerNode::Master);
        set_sidechain(
            &mut project,
            SidechainRoute::new(MixerNode::Track(first), target),
        )
        .unwrap();
        let compiled = compile(&project).unwrap();
        assert_eq!(compiled.routes[0].output, None);
        assert_eq!(compiled.routes[0].sends.len(), 1);
        assert_eq!(compiled.sidechains.len(), 1);
    }

    #[test]
    fn bus_removal_restores_outputs_and_removes_only_connections_to_that_bus() {
        let (mut project, first, second) = fixture();
        let bus = add_bus(&mut project, "Remove me").unwrap();
        let keep = add_bus(&mut project, "Keep me").unwrap();
        set_track_output(&mut project, first, RoutingDestination::Bus(bus)).unwrap();
        set_bus_output(&mut project, keep, RoutingDestination::Bus(bus)).unwrap();
        add_send(&mut project, MixerNode::Track(second), bus).unwrap();
        add_send(&mut project, MixerNode::Track(second), keep).unwrap();
        let target = compressor(&mut project, MixerNode::Bus(bus));
        set_sidechain(
            &mut project,
            SidechainRoute::new(MixerNode::Track(second), target),
        )
        .unwrap();
        let source_notes = project.find_track(second).unwrap().clips.clone();
        remove_bus(&mut project, bus).unwrap();
        assert_eq!(project.routing.buses.len(), 1);
        assert_eq!(
            project.routing.output(MixerNode::Track(first)),
            Some(RoutingDestination::Master)
        );
        assert_eq!(
            project.routing.output(MixerNode::Bus(keep)),
            Some(RoutingDestination::Master)
        );
        assert!(project.routing.sidechains.is_empty());
        let remaining = project.routing.sends(MixerNode::Track(second));
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].bus, keep);
        assert_eq!(
            serde_json::to_value(&project.find_track(second).unwrap().clips).unwrap(),
            serde_json::to_value(source_notes).unwrap()
        );
        project.validate().unwrap();
    }

    #[test]
    fn track_pruning_keeps_bus_routes_and_removes_deleted_track_keys() {
        let (mut project, first, second) = fixture();
        let bus = add_bus(&mut project, "Group").unwrap();
        set_track_output(&mut project, first, RoutingDestination::Bus(bus)).unwrap();
        set_track_output(&mut project, second, RoutingDestination::Bus(bus)).unwrap();
        let target = compressor(&mut project, MixerNode::Bus(bus));
        set_sidechain(
            &mut project,
            SidechainRoute::new(MixerNode::Track(first), target),
        )
        .unwrap();
        project.tracks.retain(|track| track.id != first);
        project.prune_raw_ideas();
        assert!(project.routing.track_route(first).is_none());
        assert!(project.routing.track_route(second).is_some());
        assert_eq!(project.routing.buses.len(), 1);
        assert!(project.routing.sidechains.is_empty());
        project.validate().unwrap();
    }

    #[test]
    fn malformed_routes_reject_missing_objects_duplicates_and_nonfinite_controls() {
        let (mut original, first, _) = fixture();
        let bus = add_bus(&mut original, "Group").unwrap();
        for invalid in [f32::NAN, f32::INFINITY, -0.001, 16.001] {
            let mut project = original.clone();
            project.routing.find_bus_mut(bus).unwrap().gain = invalid;
            assert!(project.validate().is_err());
        }
        for invalid in [f32::NAN, -1.001, 1.001] {
            let mut project = original.clone();
            project.routing.find_bus_mut(bus).unwrap().pan = invalid;
            assert!(project.validate().is_err());
        }
        let mut project = original.clone();
        project.routing.find_bus_mut(bus).unwrap().id = first;
        assert!(project.validate().unwrap_err().contains("identifier"));
        let mut project = original.clone();
        project.routing.track_routes.push(TrackRoute::new(first));
        project.routing.track_routes.push(TrackRoute::new(first));
        assert!(project.validate().unwrap_err().contains("duplicate"));
        let before = json(&original);
        assert!(
            set_track_output(
                &mut original,
                first,
                RoutingDestination::Bus(Uuid::new_v4())
            )
            .is_err()
        );
        assert_eq!(json(&original), before);
        assert!(
            set_track_output(&mut original, Uuid::new_v4(), RoutingDestination::Master).is_err()
        );
        assert_eq!(json(&original), before);
        add_send(&mut original, MixerNode::Track(first), bus).unwrap();
        let before = json(&original);
        assert!(add_send(&mut original, MixerNode::Track(first), bus).is_err());
        assert_eq!(json(&original), before);
        let send = &mut original.routing.track_route_mut_or_default(first).sends[0];
        send.gain = f32::NAN;
        assert!(original.validate().is_err());
    }

    #[test]
    fn routing_limits_are_validated_before_graph_use() {
        let (mut project, first, _) = fixture();
        project.version = crate::model::MIXER_ROUTING_PROJECT_VERSION;
        project.routing.buses = (0..MAX_BUSES + 1)
            .map(|n| MixerBus::new(format!("Bus {n}")))
            .collect();
        assert!(project.validate().unwrap_err().contains("32 buses"));
        project.routing.buses.pop();
        let buses: Vec<_> = project
            .routing
            .buses
            .iter()
            .take(MAX_SENDS_PER_NODE + 1)
            .map(|bus| bus.id)
            .collect();
        project.routing.track_route_mut_or_default(first).sends =
            buses.into_iter().map(MixerSend::new).collect();
        assert!(project.validate().unwrap_err().contains("16 sends"));
        project.routing.track_routes.clear();
        let first_bus = project.routing.buses[0].id;
        project.routing.find_bus_mut(first_bus).unwrap().name = " ".into();
        assert!(project.validate().is_err());
    }

    #[test]
    fn vst_effects_require_format_five_and_share_one_global_rack_limit() {
        let (mut project, first, second) = fixture();
        let make_effect = || {
            AudioEffect::vst3(PluginRef {
                path: "Detector.vst3".into(),
                class_id: "0123456789ABCDEF0123456789ABCDEF".into(),
                name: "Detector".into(),
                state: vec![5, 8],
                parameters: Default::default(),
            })
        };
        let vst = make_effect();
        let target = EffectTarget {
            node: MixerNode::Track(second),
            effect: vst.id,
        };
        project.find_track_mut(second).unwrap().effects.push(vst);
        assert!(project.validate().unwrap_err().contains("format 5"));
        project.version = crate::model::MIXER_ROUTING_PROJECT_VERSION;
        project.validate().unwrap();
        set_sidechain(
            &mut project,
            SidechainRoute::new(MixerNode::Track(first), target),
        )
        .unwrap();
        let bus = add_bus(&mut project, "FX group").unwrap();
        project.find_track_mut(first).unwrap().effects = (0..15).map(|_| make_effect()).collect();
        project.routing.find_bus_mut(bus).unwrap().effects =
            (0..15).map(|_| make_effect()).collect();
        project.master_effects.push(make_effect());
        assert_eq!(vst_effect_count(&project), MAX_VST_EFFECTS);
        project.validate().unwrap();
        project.master_effects.push(make_effect());
        assert!(project.validate().unwrap_err().contains("32 VST3 effects"));
    }

    #[test]
    fn routed_graph_track_bound_does_not_restrict_pure_legacy_documents() {
        let mut project = Project::new();
        for _ in 0..MAX_TRACK_ROUTES + 1 {
            project.add_track(TrackKind::Audio);
        }
        assert!(project.routing.is_empty());
        project.validate().unwrap();
        project.version = crate::model::MIXER_ROUTING_PROJECT_VERSION;
        project.routing.buses.push(MixerBus::new("Group"));
        assert!(
            project
                .validate()
                .unwrap_err()
                .contains("4096 source tracks")
        );
    }

    #[test]
    fn format_five_save_recovery_preserves_racks_routes_and_immutable_source_data() {
        let (mut project, first, second) = fixture();
        let directory = tempfile::tempdir().unwrap();
        let bus = add_bus(&mut project, "Keys group").unwrap();
        set_track_output(&mut project, second, RoutingDestination::Bus(bus)).unwrap();
        let send_id = add_send(&mut project, MixerNode::Track(first), bus).unwrap();
        project.routing.track_route_mut_or_default(first).sends[0].tap = SendTap::PreFader;
        project
            .routing
            .find_bus_mut(bus)
            .unwrap()
            .effects
            .push(AudioEffect::new(EffectKind::Reverb));
        let target = compressor(&mut project, MixerNode::Master);
        set_sidechain(
            &mut project,
            SidechainRoute::new(MixerNode::Track(second), target),
        )
        .unwrap();
        let path = directory.path().join("routing.noctave.json");
        project.save(&path).unwrap();
        project.save_recovery(&path).unwrap();
        let loaded = Project::load(&path).unwrap();
        let recovery = Project::load_recovery(&path).unwrap();
        assert_eq!(loaded.routing, project.routing);
        assert_eq!(recovery.routing, project.routing);
        assert_eq!(loaded.version, crate::model::MIXER_ROUTING_PROJECT_VERSION);
        assert_eq!(loaded.routing.sends(MixerNode::Track(first))[0].id, send_id);
        assert!(matches!(
            loaded.find_track(second).unwrap().clips[0].content,
            ClipContent::Midi { .. }
        ));
        let mut wrong_version = loaded;
        wrong_version.version = crate::model::DRUM_AUDIO_PROJECT_VERSION;
        assert!(wrong_version.validate().unwrap_err().contains("format 5"));
    }

    #[test]
    fn routing_does_not_change_source_render_signatures_or_saved_plugin_state() {
        let (mut project, first, second) = fixture();
        project.find_track_mut(second).unwrap().plugin = Some(PluginRef {
            path: "Saved.vst3".into(),
            class_id: "0123456789ABCDEF0123456789ABCDEF".into(),
            name: "Saved source".into(),
            state: vec![3, 1, 4, 1, 5],
            parameters: [(7, 0.25)].into(),
        });
        let before_track = serde_json::to_value(project.find_track(second).unwrap()).unwrap();
        let before_signature = project.render_signature(project.find_track(second).unwrap());
        let bus = add_bus(&mut project, "Source group").unwrap();
        set_track_output(&mut project, second, RoutingDestination::Bus(bus)).unwrap();
        add_send(&mut project, MixerNode::Track(first), bus).unwrap();
        assert_eq!(
            serde_json::to_value(project.find_track(second).unwrap()).unwrap(),
            before_track
        );
        assert_eq!(
            project.render_signature(project.find_track(second).unwrap()),
            before_signature
        );
    }

    #[test]
    fn shared_drum_lanes_reject_independent_routing_but_parent_routes_once() {
        let mut project = Project::new();
        let source = project.add_track(TrackKind::Midi);
        project.find_track_mut(source).unwrap().plugin = Some(PluginRef {
            path: "MT.vst3".into(),
            class_id: crate::external_drum_rack::MT_CLASS_ID.into(),
            name: "MT".into(),
            state: vec![1, 2],
            parameters: Default::default(),
        });
        crate::external_drum_rack::create(&mut project, source).unwrap();
        let lane = project
            .find_track(source)
            .unwrap()
            .external_drum_rack
            .as_ref()
            .unwrap()
            .bindings[0]
            .track_id;
        let bus = add_bus(&mut project, "Drums group").unwrap();
        set_track_output(&mut project, source, RoutingDestination::Bus(bus)).unwrap();
        let before = json(&project);
        assert!(
            set_track_output(&mut project, lane, RoutingDestination::Bus(bus))
                .unwrap_err()
                .contains("parent drum track")
        );
        assert_eq!(json(&project), before);
        assert!(add_send(&mut project, MixerNode::Track(lane), bus).is_err());
        assert_eq!(json(&project), before);
        let compiled = compile(&project).unwrap();
        assert_eq!(
            compiled.routes[compiled.node_index(MixerNode::Track(source)).unwrap()].output,
            compiled.node_index(MixerNode::Bus(bus))
        );
    }
}
