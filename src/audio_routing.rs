//! Prepared routing buffers and per-edge delay compensation. No processing
//! method allocates; graph edits are compiled before replacing live routing.
use super::BLOCK;
use crate::model::Project;
use crate::routing::{CompiledRouting, MixerNode, SendTap};
use std::collections::VecDeque;
use uuid::Uuid;

type Block = [[f32; 2]; BLOCK];
const MAX_DELAY_BYTES: usize = 64 * 1024 * 1024;

struct AudioLink {
    source: usize,
    destination: usize,
    gain: f32,
    tap: SendTap,
    enabled: bool,
    is_output: bool,
    instrument_output: Option<(usize, Box<Block>)>,
    delay: VecDeque<[f32; 2]>,
}
struct KeyLink {
    source: usize,
    target: usize,
    effect: Uuid,
    gain: f32,
    tap: SendTap,
    enabled: bool,
    prefix: usize,
    delay: VecDeque<[f32; 2]>,
}

pub(super) struct RoutingRuntime {
    pub plan: CompiledRouting,
    input: Vec<Block>,
    pre: Vec<Block>,
    post: Vec<Block>,
    links: Vec<AudioLink>,
    keys: Vec<KeyLink>,
    raw_delay: Vec<VecDeque<[f32; 2]>>,
    input_latency: Vec<usize>,
    output_latency: Vec<usize>,
    before_solo: Vec<bool>,
    after_solo: Vec<bool>,
    muted: Vec<bool>,
    gains: Vec<[f32; 2]>,
    solo: bool,
}

impl RoutingRuntime {
    pub fn reconfigure(&mut self, project: &Project) -> Result<(), String> {
        let next = crate::routing::compile(project)?;
        let same = self.plan.nodes == next.nodes
            && self.plan.routes.len() == next.routes.len()
            && self.plan.routes.iter().zip(&next.routes).all(|(a, b)| {
                a.output == b.output
                    && a.sends.len() == b.sends.len()
                    && a.sends.iter().zip(&b.sends).all(|(a, b)| {
                        a.id == b.id && a.destination == b.destination && a.tap == b.tap
                            && a.instrument_output == b.instrument_output
                    })
            })
            && self.plan.sidechains.len() == next.sidechains.len()
            && self
                .plan
                .sidechains
                .iter()
                .zip(&next.sidechains)
                .all(|(a, b)| {
                    a.id == b.id
                        && a.source == b.source
                        && a.target == b.target
                        && a.effect == b.effect
                        && a.tap == b.tap
                });
        if !same {
            *self = Self::new(project)?;
            return Ok(());
        }
        let mut index = 0;
        for route in &next.routes {
            if route.output.is_some() {
                index += 1;
            }
            for send in &route.sends {
                let edge = &mut self.links[index];
                if edge.enabled != send.enabled {
                    edge.delay.iter_mut().for_each(|frame| *frame = [0.0; 2]);
                }
                edge.gain = send.gain;
                edge.enabled = send.enabled;
                index += 1;
            }
        }
        for (key, next_key) in self.keys.iter_mut().zip(&next.sidechains) {
            if key.enabled != next_key.enabled {
                key.delay.iter_mut().for_each(|frame| *frame = [0.0; 2]);
            }
            key.gain = next_key.gain;
            key.enabled = next_key.enabled;
        }
        self.plan = next;
        self.set_controls(project);
        Ok(())
    }

    pub fn new(project: &Project) -> Result<Self, String> {
        let plan = crate::routing::compile(project)?;
        let count = plan.nodes.len();
        let mut links = Vec::new();
        for (source, route) in plan.routes.iter().enumerate() {
            if let Some(destination) = route.output {
                links.push(AudioLink {
                    source,
                    destination,
                    gain: 1.0,
                    tap: SendTap::PostFader,
                    enabled: true,
                    is_output: true,
                    instrument_output: None,
                    delay: VecDeque::new(),
                });
            }
            for send in &route.sends {
                links.push(AudioLink {
                    source,
                    destination: send.destination,
                    gain: send.gain,
                    tap: send.tap,
                    enabled: send.enabled,
                    is_output: false,
                    instrument_output: send.instrument_output.map(|bus| (bus, Box::new([[0.0; 2]; BLOCK]))),
                    delay: VecDeque::new(),
                });
            }
        }
        let keys = plan
            .sidechains
            .iter()
            .map(|key| KeyLink {
                source: key.source,
                target: key.target,
                effect: key.effect,
                gain: key.gain,
                tap: key.tap,
                enabled: key.enabled,
                prefix: 0,
                delay: VecDeque::new(),
            })
            .collect();
        let mut result = Self {
            plan,
            input: vec![[[0.0; 2]; BLOCK]; count],
            pre: vec![[[0.0; 2]; BLOCK]; count],
            post: vec![[[0.0; 2]; BLOCK]; count],
            links,
            keys,
            raw_delay: (0..count).map(|_| VecDeque::new()).collect(),
            input_latency: vec![0; count],
            output_latency: vec![0; count],
            before_solo: vec![false; count],
            after_solo: vec![false; count],
            muted: vec![false; count],
            gains: vec![[1.0; 2]; count],
            solo: false,
        };
        result.set_controls(project);
        Ok(result)
    }

    pub fn set_controls(&mut self, project: &Project) {
        self.before_solo.fill(false);
        self.after_solo.fill(false);
        self.solo = false;
        for (index, node) in self.plan.nodes.iter().enumerate() {
            let (gain, pan, muted, solo) = match *node {
                MixerNode::Track(id) => project
                    .find_track(id)
                    .map_or((0.0, 0.0, true, false), |track| {
                        (track.gain, track.pan, track.muted, track.solo)
                    }),
                MixerNode::Bus(id) => project
                    .routing
                    .find_bus(id)
                    .map_or((0.0, 0.0, true, false), |bus| {
                        (bus.gain, bus.pan, bus.muted, bus.solo)
                    }),
                MixerNode::Master => (1.0, 0.0, false, false),
            };
            self.muted[index] = muted;
            self.gains[index] = [gain * (1.0 - pan.max(0.0)), gain * (1.0 + pan.min(0.0))];
            self.before_solo[index] = solo;
            self.after_solo[index] = solo;
            self.solo |= solo;
        }
        // A solo bus admits its ancestors only along paths into that bus;
        // unrelated dry outputs and parallel returns remain excluded.
        for &node in self.plan.order.iter().rev() {
            for edge in self
                .links
                .iter()
                .filter(|edge| edge.enabled && edge.source == node)
            {
                self.before_solo[node] |= self.before_solo[edge.destination];
            }
        }
        for &node in &self.plan.order {
            for edge in self
                .links
                .iter()
                .filter(|edge| edge.enabled && edge.source == node)
            {
                self.after_solo[edge.destination] |= self.after_solo[node];
            }
        }
    }

    pub fn begin(&mut self, frames: usize) {
        for block in &mut self.input {
            block[..frames].fill([0.0; 2]);
        }
        for block in &mut self.pre {
            block[..frames].fill([0.0; 2]);
        }
        for block in &mut self.post {
            block[..frames].fill([0.0; 2]);
        }
        for (_, samples) in self.links.iter_mut().filter_map(|edge| edge.instrument_output.as_mut()) {
            samples[..frames].fill([0.0; 2]);
        }
    }

    pub fn configure_latency(
        &mut self,
        source: &[usize],
        rack: &[usize],
        rate: u32,
        mut prefix: impl FnMut(usize, Uuid) -> usize,
    ) -> Result<usize, String> {
        for &node in &self.plan.order {
            let mut input = source.get(node).copied().unwrap_or(0);
            for edge in self
                .links
                .iter()
                .filter(|edge| edge.enabled && edge.destination == node)
            {
                input = input.max(edge.arrival(source, &self.output_latency));
            }
            for key in self
                .keys
                .iter()
                .filter(|key| key.enabled && key.target == node)
            {
                input = input.max(self.output_latency[key.source]);
            }
            self.input_latency[node] = input;
            self.output_latency[node] = input.saturating_add(rack.get(node).copied().unwrap_or(0));
            if self.output_latency[node] > rate as usize * 2 {
                return Err(
                    "Routed audio latency exceeds the two-second compensation limit".into(),
                );
            }
        }
        let mut storage = 0usize;
        for node in 0..self.raw_delay.len() {
            let frames =
                self.input_latency[node].saturating_sub(source.get(node).copied().unwrap_or(0));
            if node < self.plan.track_count {
                storage = storage.saturating_add(frames);
            }
        }
        for edge in &self.links {
            storage = storage.saturating_add(
                self.input_latency[edge.destination]
                    .saturating_sub(edge.arrival(source, &self.output_latency)),
            );
        }
        for key in &mut self.keys {
            key.prefix = prefix(key.target, key.effect);
            storage = storage.saturating_add(
                self.input_latency[key.target]
                    .saturating_add(key.prefix)
                    .saturating_sub(self.output_latency[key.source]),
            );
        }
        if storage.saturating_mul(std::mem::size_of::<[f32; 2]>()) > MAX_DELAY_BYTES {
            return Err(
                "Routing delay compensation needs more than the 64 MiB storage limit".into(),
            );
        }
        for (node, &source_latency) in source.iter().enumerate().take(self.plan.track_count) {
            resize_delay(
                &mut self.raw_delay[node],
                self.input_latency[node].saturating_sub(source_latency),
            );
        }
        for edge in &mut self.links {
            let arrival = edge.arrival(source, &self.output_latency);
            resize_delay(
                &mut edge.delay,
                self.input_latency[edge.destination]
                    .saturating_sub(arrival),
            );
        }
        for key in &mut self.keys {
            resize_delay(
                &mut key.delay,
                self.input_latency[key.target]
                    .saturating_add(key.prefix)
                    .saturating_sub(self.output_latency[key.source]),
            );
        }
        Ok(self.output_latency[self.plan.master])
    }

    pub fn add_raw(&mut self, track: usize, raw: &[[f32; 2]]) {
        for (index, &frame) in raw.iter().enumerate() {
            let frame = delayed(&mut self.raw_delay[track], frame);
            self.input[track][index][0] += frame[0];
            self.input[track][index][1] += frame[1];
        }
    }

    pub fn capture_instrument_outputs(
        &mut self,
        track: usize,
        frames: usize,
        mut source: impl FnMut(usize, &mut [f32], &mut [f32]) -> Result<(), String>,
    ) -> Result<f32, String> {
        let mut left = [0.0; BLOCK];
        let mut right = [0.0; BLOCK];
        let mut peak = 0.0_f32;
        for edge in self.links.iter_mut().filter(|edge| edge.source == track && edge.enabled) {
            if let Some((port, samples)) = &mut edge.instrument_output {
                left[..frames].fill(0.0);
                right[..frames].fill(0.0);
                source(*port, &mut left[..frames], &mut right[..frames])?;
                for index in 0..frames {
                    samples[index] = [left[index], right[index]];
                    peak = peak.max(left[index].abs()).max(right[index].abs());
                }
            }
        }
        Ok(peak)
    }
    pub fn input(&self, node: usize, frames: usize) -> Block {
        let mut result = [[0.0; 2]; BLOCK];
        result[..frames].copy_from_slice(&self.input[node][..frames]);
        result
    }
    pub fn key(&mut self, node: usize, effect: Uuid, destination: &mut [[f32; 2]]) -> bool {
        let Some(key) = self
            .keys
            .iter_mut()
            .find(|key| key.target == node && key.effect == effect && key.enabled)
        else {
            return false;
        };
        let source = match key.tap {
            SendTap::PreFader => &self.pre[key.source],
            SendTap::PostFader => &self.post[key.source],
        };
        for (index, out) in destination.iter_mut().enumerate() {
            *out = delayed(
                &mut key.delay,
                source[index].map(|sample| sample * key.gain),
            );
        }
        true
    }
    #[cfg(test)]
    pub fn finish(&mut self, node: usize, frames: &[[f32; 2]]) {
        self.finish_captured_automated(node, frames, None, |_, _, _| false, |_, _, _| {});
    }

    pub fn finish_captured_automated(
        &mut self,
        node: usize,
        frames: &[[f32; 2]],
        node_gains: Option<&[[f32; 2]]>,
        mut fill_send_gain: impl FnMut(Uuid, f32, &mut [f32]) -> bool,
        mut capture: impl FnMut(usize, usize, [f32; 2]),
    ) {
        let audible =
            !self.muted[node] && (!self.solo || self.before_solo[node] || self.after_solo[node]);
        for (index, &frame) in frames.iter().enumerate() {
            self.pre[node][index] = if audible { frame } else { [0.0; 2] };
            let g = node_gains
                .and_then(|g| g.get(index))
                .copied()
                .unwrap_or(self.gains[node]);
            self.post[node][index] = [
                self.pre[node][index][0] * g[0],
                self.pre[node][index][1] * g[1],
            ];
        }
        let mut send_buf = [0.0_f32; BLOCK];
        let count = frames.len();
        for edge in self
            .links
            .iter_mut()
            .filter(|edge| edge.source == node && edge.enabled)
        {
            let selected = !self.solo
                || (self.before_solo[node] && self.before_solo[edge.destination])
                || (self.after_solo[node] && self.after_solo[edge.destination]);
            let has_send_auto = !edge.is_output && edge.instrument_output.is_none()
                && matches!(self.plan.nodes[edge.destination], MixerNode::Bus(_))
                && if let MixerNode::Bus(bus_id) = self.plan.nodes[edge.destination] {
                    fill_send_gain(bus_id, edge.gain, &mut send_buf[..count])
                } else {
                    false
                };
            let source = match &edge.instrument_output {
                Some((_, samples)) => samples.as_ref(),
                None => match edge.tap {
                    SendTap::PreFader => &self.pre[node],
                    SendTap::PostFader => &self.post[node],
                },
            };
            for (index, frame) in source[..count].iter().enumerate() {
                let g = if has_send_auto { send_buf[index] } else { edge.gain };
                let contribution = delayed(
                    &mut edge.delay,
                    if selected && audible {
                        [frame[0] * g, frame[1] * g]
                    } else {
                        [0.0; 2]
                    },
                );
                self.input[edge.destination][index][0] += contribution[0];
                self.input[edge.destination][index][1] += contribution[1];
                if edge.destination == self.plan.master {
                    capture(node, index, contribution);
                }
            }
        }
    }
    /// Audible terminal channels, including groups and returns. UUIDs are
    /// globally unique across source tracks and mixer buses.
    pub fn terminal_nodes(&self) -> Vec<(usize, Uuid)> {
        self.plan
            .nodes
            .iter()
            .enumerate()
            .filter_map(|(index, node)| {
                let audible = !self.muted[index]
                    && (!self.solo || self.before_solo[index] || self.after_solo[index]);
                let selected = !self.solo
                    || (self.before_solo[index] && self.before_solo[self.plan.master])
                    || (self.after_solo[index] && self.after_solo[self.plan.master]);
                if !audible || !selected || self.plan.routes[index].output != Some(self.plan.master)
                {
                    return None;
                }
                match *node {
                    MixerNode::Track(id) | MixerNode::Bus(id) => Some((index, id)),
                    MixerNode::Master => None,
                }
            })
            .collect()
    }

    /// Control-path source eligibility for offline preparation/validation.
    /// A channel must reach an audible Master path, or supply an enabled
    /// detector used on such a path. This is deliberately conservative about
    /// whether a target effect actually consumes its connected detector.
    pub fn audible_nodes(&self) -> Vec<bool> {
        let mut eligible = vec![false; self.plan.nodes.len()];
        eligible[self.plan.master] = true;
        for &node in self.plan.order.iter().rev() {
            if node == self.plan.master {
                continue;
            }
            let audible = !self.muted[node]
                && (!self.solo || self.before_solo[node] || self.after_solo[node]);
            if !audible {
                continue;
            }
            eligible[node] = self.links.iter().any(|edge| {
                let selected = !self.solo
                    || (self.before_solo[node] && self.before_solo[edge.destination])
                    || (self.after_solo[node] && self.after_solo[edge.destination]);
                edge.source == node && edge.enabled && selected && eligible[edge.destination]
            }) || self
                .keys
                .iter()
                .any(|key| key.source == node && key.enabled && eligible[key.target]);
        }
        eligible
    }
    pub fn output(&self, node: usize) -> &Block {
        &self.post[node]
    }
    pub fn reset(&mut self) {
        for delay in &mut self.raw_delay {
            delay.iter_mut().for_each(|frame| *frame = [0.0; 2]);
        }
        for edge in &mut self.links {
            edge.delay.iter_mut().for_each(|frame| *frame = [0.0; 2]);
        }
        for key in &mut self.keys {
            key.delay.iter_mut().for_each(|frame| *frame = [0.0; 2]);
        }
        self.begin(BLOCK);
    }
}

impl AudioLink {
    fn arrival(&self, source: &[usize], output: &[usize]) -> usize {
        if self.instrument_output.is_some() {
            source.get(self.source).copied().unwrap_or(0)
        } else {
            output[self.source]
        }
    }
}

fn resize_delay(delay: &mut VecDeque<[f32; 2]>, frames: usize) {
    if delay.len() != frames {
        *delay = std::iter::repeat_n([0.0; 2], frames).collect();
    }
}
fn delayed(delay: &mut VecDeque<[f32; 2]>, frame: [f32; 2]) -> [f32; 2] {
    if delay.is_empty() {
        frame
    } else {
        let out = delay.pop_front().unwrap_or([0.0; 2]);
        delay.push_back(frame);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::audio_effects::AudioRack;
    use crate::effects::{AudioEffect, EffectKind, EffectSettings};
    use crate::model::TrackKind;
    use crate::routing::{self, EffectTarget, RoutingDestination, SidechainRoute};
    use std::path::Path;

    #[test]
    fn offline_eligibility_follows_audible_groups_detectors_and_bus_solo() {
        let mut project = Project::new();
        let grouped = project.add_track(TrackKind::Audio);
        let detector = project.add_track(TrackKind::Audio);
        let disconnected = project.add_track(TrackKind::Audio);
        let direct = project.add_track(TrackKind::Audio);
        let bus = routing::add_bus(&mut project, "Eligible group").unwrap();
        routing::set_track_output(&mut project, grouped, RoutingDestination::Bus(bus)).unwrap();
        routing::set_track_output(&mut project, detector, RoutingDestination::None).unwrap();
        routing::set_track_output(&mut project, disconnected, RoutingDestination::None).unwrap();
        let compressor = AudioEffect::new(EffectKind::Compressor);
        let target = compressor.id;
        project
            .routing
            .find_bus_mut(bus)
            .unwrap()
            .effects
            .push(compressor);
        routing::set_sidechain(
            &mut project,
            SidechainRoute::new(
                MixerNode::Track(detector),
                EffectTarget {
                    node: MixerNode::Bus(bus),
                    effect: target,
                },
            ),
        )
        .unwrap();
        let runtime = RoutingRuntime::new(&project).unwrap();
        assert_eq!(
            runtime.audible_nodes(),
            vec![true, true, false, true, true, true]
        );
        project.routing.sidechains[0].enabled = false;
        assert_eq!(
            RoutingRuntime::new(&project).unwrap().audible_nodes(),
            vec![true, false, false, true, true, true]
        );
        project.routing.sidechains[0].enabled = true;
        project.routing.find_bus_mut(bus).unwrap().muted = true;
        assert_eq!(
            RoutingRuntime::new(&project).unwrap().audible_nodes(),
            vec![false, false, false, true, false, true]
        );
        let group = project.routing.find_bus_mut(bus).unwrap();
        group.muted = false;
        group.solo = true;
        // Detector samples are gated by the same source solo policy as DSP;
        // a non-soloed disconnected detector cannot be claimed as audible.
        assert_eq!(
            RoutingRuntime::new(&project).unwrap().audible_nodes(),
            vec![true, false, false, false, true, true]
        );
        project.find_track_mut(detector).unwrap().solo = true;
        assert_eq!(
            RoutingRuntime::new(&project).unwrap().audible_nodes(),
            vec![true, true, false, false, true, true]
        );
        assert!(project.find_track(direct).is_some());
    }

    fn racks(project: &Project, runtime: &RoutingRuntime) -> Vec<AudioRack> {
        runtime
            .plan
            .nodes
            .iter()
            .map(|node| {
                let effects = match *node {
                    MixerNode::Track(id) => &project.find_track(id).unwrap().effects,
                    MixerNode::Bus(id) => &project.routing.find_bus(id).unwrap().effects,
                    MixerNode::Master => &project.master_effects,
                };
                let mut rack = AudioRack::new(48_000);
                rack.update(effects, Path::new("."), false, project.time_signature)
                    .unwrap();
                rack
            })
            .collect()
    }

    fn render(runtime: &mut RoutingRuntime, racks: &mut [AudioRack], raw: &[Block]) -> Block {
        runtime.begin(BLOCK);
        for (track, raw) in raw.iter().enumerate().take(runtime.plan.track_count) {
            runtime.add_raw(track, raw);
        }
        for ordinal in 0..runtime.plan.order.len() {
            let node = runtime.plan.order[ordinal];
            let mut block = runtime.input(node, BLOCK);
            racks[node]
                .process(
                    &mut block,
                    |effect, key| runtime.key(node, effect, key),
                    120.0,
                    0,
                    0.0,
                    true,
                )
                .unwrap();
            runtime.finish(node, &block);
        }
        *runtime.output(runtime.plan.master)
    }

    fn no_latency(runtime: &mut RoutingRuntime) {
        let count = runtime.plan.nodes.len();
        runtime
            .configure_latency(&vec![0; count], &vec![0; count], 48_000, |_, _| 0)
            .unwrap();
    }

    #[test]
    fn instrument_aux_uses_its_own_strip_and_clears_between_blocks() {
        let mut project = Project::new();
        let track = project.add_track(TrackKind::Midi);
        let source = project.find_track_mut(track).unwrap();
        source.gain = 0.5;
        source.plugin = Some(crate::model::PluginRef {
            path: "Kit.vst3".into(), class_id: "0123456789ABCDEF0123456789ABCDEF".into(),
            name: "Kit".into(), state: Vec::new(), parameters: Default::default(),
        });
        let port = routing::InstrumentOutput { track, index: 1 };
        routing::route_instrument_output(&mut project, port, None, Some("Snare")).unwrap();
        let bus = &mut project.routing.buses[0];
        bus.gain = 0.25;
        bus.solo = true;
        let mut runtime = RoutingRuntime::new(&project).unwrap();
        no_latency(&mut runtime);
        runtime.begin(1);
        runtime.links.iter_mut().find_map(|link| link.instrument_output.as_mut()).unwrap().1[0] = [0.8, 0.4];
        runtime.finish(0, &[[0.6; 2]]);
        runtime.finish(1, &runtime.input(1, 1)[..1]);
        assert_eq!(runtime.input(runtime.plan.master, 1)[0], [0.2, 0.1]);
        runtime.begin(1);
        runtime.finish(0, &[[0.6; 2]]);
        runtime.finish(1, &runtime.input(1, 1)[..1]);
        assert_eq!(runtime.input(runtime.plan.master, 1)[0], [0.0; 2]);
        let saved = serde_json::to_string(&project).unwrap();
        let restored: Project = serde_json::from_str(&saved).unwrap();
        assert_eq!(restored.routing.buses[0].instrument_input, Some(port));
    }

    #[test]
    fn pre_post_sends_follow_inserts_and_apply_gain_pan_once_with_no_dry_output() {
        let mut project = Project::new();
        let track = project.add_track(TrackKind::Audio);
        let pre_bus = routing::add_bus(&mut project, "Pre return").unwrap();
        let post_bus = routing::add_bus(&mut project, "Post return").unwrap();
        routing::set_track_output(&mut project, track, RoutingDestination::None).unwrap();
        routing::add_send(&mut project, MixerNode::Track(track), pre_bus).unwrap();
        routing::add_send(&mut project, MixerNode::Track(track), post_bus).unwrap();
        let source = project.find_track_mut(track).unwrap();
        source.gain = 0.25;
        source.pan = 0.5;
        let mut insert = AudioEffect::new(EffectKind::Gain);
        insert.settings = EffectSettings::Gain {
            gain_db: 20.0 * 2.0_f32.log10(),
        };
        source.effects.push(insert);
        let sends = &mut project.routing.track_route_mut_or_default(track).sends;
        sends[0].tap = SendTap::PreFader;
        sends[0].gain = 0.5;
        sends[1].tap = SendTap::PostFader;
        sends[1].gain = 2.0;
        project.routing.find_bus_mut(pre_bus).unwrap().gain = 0.5;
        let mut runtime = RoutingRuntime::new(&project).unwrap();
        no_latency(&mut runtime);
        let mut racks = racks(&project, &runtime);
        let output = render(&mut runtime, &mut racks, &[[[0.5; 2]; BLOCK]]);
        assert!((output[BLOCK - 1][0] - 0.5).abs() < 1e-6);
        assert!((output[BLOCK - 1][1] - 0.75).abs() < 1e-6);
        project.find_track_mut(track).unwrap().muted = true;
        runtime.reconfigure(&project).unwrap();
        assert!(
            render(&mut runtime, &mut racks, &[[[0.5; 2]; BLOCK]])
                .iter()
                .flatten()
                .all(|value| *value == 0.0)
        );
    }

    #[test]
    fn bus_solo_admits_only_its_ancestors_while_track_solo_retains_its_parallel_returns() {
        let mut project = Project::new();
        let a = project.add_track(TrackKind::Audio);
        let _b = project.add_track(TrackKind::Audio);
        let group = routing::add_bus(&mut project, "Guitar group").unwrap();
        let return_bus = routing::add_bus(&mut project, "Parallel space").unwrap();
        routing::set_track_output(&mut project, a, RoutingDestination::Bus(group)).unwrap();
        routing::add_send(&mut project, MixerNode::Track(a), return_bus).unwrap();
        project.routing.track_route_mut_or_default(a).sends[0].gain = 1.0;
        project.routing.find_bus_mut(group).unwrap().gain = 0.5;
        project.routing.find_bus_mut(group).unwrap().solo = true;
        let mut runtime = RoutingRuntime::new(&project).unwrap();
        no_latency(&mut runtime);
        let mut racks = racks(&project, &runtime);
        let raw = [[[1.0; 2]; BLOCK], [[0.2; 2]; BLOCK]];
        assert_eq!(render(&mut runtime, &mut racks, &raw)[0], [0.5; 2]);
        project.routing.find_bus_mut(group).unwrap().solo = false;
        project.find_track_mut(a).unwrap().solo = true;
        runtime.reconfigure(&project).unwrap();
        assert_eq!(render(&mut runtime, &mut racks, &raw)[0], [1.5; 2]);
        project.routing.find_bus_mut(group).unwrap().muted = true;
        runtime.reconfigure(&project).unwrap();
        assert_eq!(render(&mut runtime, &mut racks, &raw)[0], [1.0; 2]);
    }

    #[test]
    fn silent_connected_sidechain_is_not_internal_detection_and_key_never_bleeds_into_mix() {
        let mut project = Project::new();
        let key = project.add_track(TrackKind::Audio);
        let target = project.add_track(TrackKind::Audio);
        routing::set_track_output(&mut project, key, RoutingDestination::None).unwrap();
        let mut compressor = AudioEffect::new(EffectKind::Compressor);
        compressor.settings = EffectSettings::Compressor {
            threshold_db: -30.0,
            ratio: 20.0,
            attack_ms: 0.1,
            release_ms: 10.0,
            knee_db: 0.0,
            makeup_db: 0.0,
        };
        let effect = compressor.id;
        project
            .find_track_mut(target)
            .unwrap()
            .effects
            .push(compressor);
        routing::set_sidechain(
            &mut project,
            SidechainRoute::new(
                MixerNode::Track(key),
                EffectTarget {
                    node: MixerNode::Track(target),
                    effect,
                },
            ),
        )
        .unwrap();
        let mut runtime = RoutingRuntime::new(&project).unwrap();
        no_latency(&mut runtime);
        let mut racks = racks(&project, &runtime);
        for _ in 0..12 {
            let output = render(
                &mut runtime,
                &mut racks,
                &[[[1.0; 2]; BLOCK], [[0.0; 2]; BLOCK]],
            );
            assert!(
                output.iter().flatten().all(|value| *value == 0.0),
                "detector signal must not become audio"
            );
        }
        project.find_track_mut(key).unwrap().muted = true;
        runtime.reconfigure(&project).unwrap();
        let mut output = [[0.0; 2]; BLOCK];
        for _ in 0..120 {
            output = render(
                &mut runtime,
                &mut racks,
                &[[[1.0; 2]; BLOCK], [[1.0; 2]; BLOCK]],
            );
        }
        assert!(
            output[BLOCK - 1][0] > 0.99,
            "a muted external key is connected silence, not the loud target itself"
        );
        project.routing.sidechains[0].enabled = false;
        runtime.reconfigure(&project).unwrap();
        for _ in 0..12 {
            output = render(
                &mut runtime,
                &mut racks,
                &[[[1.0; 2]; BLOCK], [[1.0; 2]; BLOCK]],
            );
        }
        assert!(
            output[BLOCK - 1][0] < 0.1,
            "disconnecting the key restores internal compression"
        );
    }

    #[test]
    fn compensation_aligns_parallel_transients_across_block_boundaries_and_reset_clears_tails() {
        let mut project = Project::new();
        let a = project.add_track(TrackKind::Audio);
        let b = project.add_track(TrackKind::Audio);
        let group = routing::add_bus(&mut project, "Aligned sum").unwrap();
        routing::set_track_output(&mut project, a, RoutingDestination::Bus(group)).unwrap();
        routing::set_track_output(&mut project, b, RoutingDestination::Bus(group)).unwrap();
        let mut runtime = RoutingRuntime::new(&project).unwrap();
        let count = runtime.plan.nodes.len();
        let mut sources = vec![0; count];
        sources[1] = 9;
        let mut rack_latency = vec![0; count];
        rack_latency[0] = 17;
        assert_eq!(
            runtime
                .configure_latency(&sources, &rack_latency, 48_000, |_, _| 0)
                .unwrap(),
            17
        );
        let mut rack_delay = VecDeque::from(vec![[0.0; 2]; 17]);
        let mut rendered = Vec::new();
        for block_index in 0..2 {
            runtime.begin(BLOCK);
            let mut raw_a = [[0.0; 2]; BLOCK];
            let mut raw_b = [[0.0; 2]; BLOCK];
            for index in 0..BLOCK {
                let absolute = block_index * BLOCK + index;
                if absolute == BLOCK - 1 {
                    raw_a[index] = [1.0; 2];
                }
                if absolute == BLOCK - 1 + 9 {
                    raw_b[index] = [1.0; 2];
                }
            }
            runtime.add_raw(0, &raw_a);
            runtime.add_raw(1, &raw_b);
            for ordinal in 0..runtime.plan.order.len() {
                let node = runtime.plan.order[ordinal];
                let mut processed = runtime.input(node, BLOCK);
                if node == 0 {
                    for frame in &mut processed {
                        *frame = delayed(&mut rack_delay, *frame);
                    }
                }
                runtime.finish(node, &processed);
            }
            rendered.extend_from_slice(runtime.output(runtime.plan.master));
        }
        assert_eq!(
            rendered.iter().position(|frame| frame[0] != 0.0),
            Some(BLOCK - 1 + 17)
        );
        assert_eq!(rendered[BLOCK - 1 + 17], [2.0; 2]);
        assert_eq!(rendered.iter().filter(|frame| frame[0] != 0.0).count(), 1);
        runtime.reset();
        assert!(
            runtime
                .links
                .iter()
                .all(|edge| edge.delay.iter().all(|frame| *frame == [0.0; 2]))
        );
    }

    #[test]
    fn sidechain_compensation_includes_insert_prefix_latency_at_the_target() {
        let mut project = Project::new();
        let key = project.add_track(TrackKind::Audio);
        let target = project.add_track(TrackKind::Audio);
        routing::set_track_output(&mut project, key, RoutingDestination::None).unwrap();
        let compressor = AudioEffect::new(EffectKind::Compressor);
        let effect = compressor.id;
        project
            .find_track_mut(target)
            .unwrap()
            .effects
            .push(compressor);
        routing::set_sidechain(
            &mut project,
            SidechainRoute::new(
                MixerNode::Track(key),
                EffectTarget {
                    node: MixerNode::Track(target),
                    effect,
                },
            ),
        )
        .unwrap();
        let mut runtime = RoutingRuntime::new(&project).unwrap();
        let count = runtime.plan.nodes.len();
        let mut source_latency = vec![0; count];
        source_latency[0] = 5;
        let mut rack_latency = vec![0; count];
        rack_latency[1] = 13;
        assert_eq!(
            runtime
                .configure_latency(&source_latency, &rack_latency, 48_000, |node, id| {
                    if node == 1 && id == effect { 13 } else { 0 }
                })
                .unwrap(),
            18
        );
        runtime.begin(BLOCK);
        let mut key_raw = [[0.0; 2]; BLOCK];
        key_raw[5] = [1.0; 2];
        let mut target_raw = [[0.0; 2]; BLOCK];
        target_raw[0] = [1.0; 2];
        runtime.add_raw(0, &key_raw);
        runtime.add_raw(1, &target_raw);
        let key_audio = runtime.input(0, BLOCK);
        runtime.finish(0, &key_audio);
        let target_input = runtime.input(1, BLOCK);
        assert_eq!(target_input[5], [1.0; 2]);
        let mut detector = [[0.0; 2]; BLOCK];
        assert!(runtime.key(1, effect, &mut detector));
        assert_eq!(detector.iter().position(|frame| frame[0] != 0.0), Some(18));
        let mut processed = [[0.0; 2]; BLOCK];
        processed[13..].copy_from_slice(&target_input[..BLOCK - 13]);
        assert_eq!(processed, detector);
        runtime.finish(1, &processed);
        let master = runtime.plan.master;
        let master_input = runtime.input(master, BLOCK);
        runtime.finish(master, &master_input);
        assert_eq!(runtime.output(master)[18], [1.0; 2]);
    }
}
