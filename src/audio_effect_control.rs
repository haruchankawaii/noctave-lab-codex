//! Asynchronous insert controller requests. Every result belongs to the exact
//! project, effect slot, component instance and saved reference that requested it.
use super::{Command, Engine, EngineEvent, Renderer};
use crate::model::PluginRef;
use crate::plugins::ParameterInfo;
use crate::routing::EffectTarget;
use crossbeam_channel::{Receiver, Sender};
use std::collections::HashMap;
use std::time::{Duration, Instant};
use uuid::Uuid;

pub(super) enum EffectCommand {
    Editor {
        target: EffectTarget,
        reference: PluginRef,
        open: bool,
    },
    Parameter {
        target: EffectTarget,
        reference: PluginRef,
        id: u32,
        value: f64,
    },
    Parameters {
        target: EffectTarget,
        reference: PluginRef,
    },
}

impl Engine {
    pub fn open_effect_editor(&self, target: EffectTarget, reference: PluginRef) {
        let _ = self.commands.send(Command::Effect(EffectCommand::Editor {
            target,
            reference,
            open: true,
        }));
    }
    pub fn close_effect_editor(&self, target: EffectTarget, reference: PluginRef) {
        let _ = self.commands.send(Command::Effect(EffectCommand::Editor {
            target,
            reference,
            open: false,
        }));
    }
    pub fn set_effect_parameter(
        &self,
        target: EffectTarget,
        reference: PluginRef,
        id: u32,
        value: f64,
    ) {
        if value.is_finite() && (0.0..=1.0).contains(&value) {
            let _ = self
                .commands
                .send(Command::Effect(EffectCommand::Parameter {
                    target,
                    reference,
                    id,
                    value,
                }));
        }
    }
    pub fn request_effect_parameters(&self, target: EffectTarget, reference: PluginRef) {
        let _ = self
            .commands
            .send(Command::Effect(EffectCommand::Parameters {
                target,
                reference,
            }));
    }
}

struct EffectQuery<T> {
    project_id: Uuid,
    target: EffectTarget,
    instance_id: Uuid,
    reference: PluginRef,
    result: Receiver<Result<T, String>>,
    started: Instant,
}

fn poll<T>(query: &EffectQuery<T>) -> Option<Result<T, String>> {
    match query.result.try_recv() {
        Ok(result) => Some(result),
        Err(crossbeam_channel::TryRecvError::Disconnected) => {
            Some(Err("VST3 effect controller query disconnected".into()))
        }
        Err(crossbeam_channel::TryRecvError::Empty)
            if query.started.elapsed() >= Duration::from_secs(10) =>
        {
            Some(Err(
                "VST3 effect controller query timed out after 10 seconds".into(),
            ))
        }
        Err(crossbeam_channel::TryRecvError::Empty) => None,
    }
}

fn current<T>(renderer: &Renderer, query: &EffectQuery<T>) -> bool {
    renderer.project.id == query.project_id
        && renderer.effect_rack(query.target.node).is_some_and(|rack| {
            rack.reference(query.target.effect) == Some(&query.reference)
                && rack
                    .plugin(query.target.effect)
                    .is_some_and(|plugin| plugin.instance_id() == query.instance_id)
        })
}

#[derive(Default)]
pub(super) struct EffectControl {
    parameters: Vec<EffectQuery<Vec<ParameterInfo>>>,
    editors: HashMap<EffectTarget, (Uuid, bool)>,
    last_editor_poll: Option<Instant>,
}

impl EffectControl {
    pub fn handle(
        &mut self,
        command: EffectCommand,
        renderer: &mut Renderer,
        events: &Sender<EngineEvent>,
    ) {
        let (target, reference) = match &command {
            EffectCommand::Editor {
                target, reference, ..
            }
            | EffectCommand::Parameter {
                target, reference, ..
            }
            | EffectCommand::Parameters { target, reference } => (*target, reference),
        };
        let Some(rack) = renderer.effect_rack_mut(target.node) else {
            return;
        };
        if rack.reference(target.effect) != Some(reference) {
            return;
        }
        let Some(plugin) = rack.plugin_mut(target.effect) else {
            return;
        };
        let result = match command {
            EffectCommand::Editor { open, .. } => plugin.request_editor(open),
            EffectCommand::Parameter { id, value, .. } => plugin.set_parameter(id, value),
            EffectCommand::Parameters { reference, .. } => {
                if self.parameters.iter().any(|query| query.target == target) {
                    return;
                }
                let instance_id = plugin.instance_id();
                match plugin.request_parameters() {
                    Ok(result) => {
                        self.parameters.push(EffectQuery {
                            project_id: renderer.project.id,
                            target,
                            instance_id,
                            reference,
                            result,
                            started: Instant::now(),
                        });
                        Ok(())
                    }
                    Err(error) => Err(error),
                }
            }
        };
        if let Err(error) = result {
            let _ = events.send(EngineEvent::Message(error));
        }
    }

    pub fn poll(&mut self, renderer: &mut Renderer, events: &Sender<EngineEvent>) {
        self.parameters.retain(|query| {
            if !current(renderer, query) {
                return false;
            }
            let Some(result) = poll(query) else {
                return true;
            };
            match result {
                Ok(values) => {
                    let plugin = renderer
                        .effect_rack(query.target.node)
                        .and_then(|rack| rack.plugin(query.target.effect))
                        .expect("Validated effect instance");
                    let _ = events.send(EngineEvent::EffectParameters {
                        project_id: query.project_id,
                        target: query.target,
                        instance_id: query.instance_id,
                        reference: query.reference.clone(),
                        values,
                        sidechain_supported: plugin.has_sidechain(),
                        editor_open: plugin.editor_is_open(),
                    });
                }
                Err(error) => {
                    let _ = events.send(EngineEvent::Message(error));
                }
            }
            false
        });
        if self
            .last_editor_poll
            .is_some_and(|last| last.elapsed() < Duration::from_millis(100))
        {
            return;
        }
        self.last_editor_poll = Some(Instant::now());
        let targets = renderer.effect_targets();
        for target in &targets {
            let Some(rack) = renderer.effect_rack_mut(target.node) else {
                continue;
            };
            let Some(plugin) = rack.plugin_mut(target.effect) else {
                continue;
            };
            if let Err(error) = plugin.service_editor() {
                let _ = plugin.request_editor(false);
                let _ = events.send(EngineEvent::Message(error));
            }
            let identity = (plugin.instance_id(), plugin.editor_is_open());
            if self.editors.insert(*target, identity) != Some(identity)
                && let Some(reference) = rack.reference(target.effect).cloned()
            {
                let _ = events.send(EngineEvent::EffectEditorState {
                    project_id: renderer.project.id,
                    target: *target,
                    instance_id: identity.0,
                    reference,
                    open: identity.1,
                });
            }
        }
        self.editors.retain(|target, _| targets.contains(target));
    }
}

#[derive(Default)]
pub(super) struct EffectSnapshot {
    queries: Vec<EffectQuery<Vec<u8>>>,
    automation_guards: Vec<std::sync::Arc<()>>,
}

impl EffectSnapshot {
    pub fn begin(renderer: &mut Renderer, failures: &mut Vec<String>, node: Option<crate::routing::MixerNode>) -> Self {
        let mut snapshot = Self::default();
        let project_id = renderer.project.id;
        for target in renderer.effect_targets().into_iter().filter(|target| node.is_none_or(|node| target.node == node)) {
            let Some(rack) = renderer.effect_rack_mut(target.node) else {
                failures.push("An effect rack disappeared during state capture; retry save".into());
                continue;
            };
            let Some(reference) = rack.reference(target.effect).cloned() else {
                failures.push("A configured VST3 effect has no saved reference; retry save".into());
                continue;
            };
            let enabled = rack.is_enabled(target.effect);
            let Some(plugin) = rack.plugin_mut(target.effect) else {
                if enabled {
                    failures.push(format!("{}: wait for the VST3 effect to finish loading, or bypass the failed insert, before saving/rendering", reference.name));
                }
                continue;
            };
            if plugin.unavailable() {continue;}
            let guard = match plugin.suspend_automation_for_snapshot().and_then(|guard| {
                plugin.flush_pending_parameters()?;
                Ok(guard)
            }) {
                Ok(guard) => guard,
                Err(error) => {
                    failures.push(format!("{}: {error}", reference.name));
                    continue;
                }
            };
            match plugin.request_state() {
                Ok(result) => {
                    snapshot.automation_guards.push(guard);
                    snapshot.queries.push(EffectQuery {
                        project_id,
                        target,
                        instance_id: plugin.instance_id(),
                        reference,
                        result,
                        started: Instant::now(),
                    });
                }
                Err(error) => failures.push(format!("{}: {error}", reference.name)),
            }
        }
        snapshot
    }

    /// Returns true only when every exact-instance query has completed. Late
    /// results after replacement can never acknowledge or overwrite a new slot.
    pub fn poll(
        &mut self,
        renderer: &mut Renderer,
        events: &Sender<EngineEvent>,
        failures: &mut Vec<String>,
    ) -> bool {
        self.queries.retain(|query| {
            if !current(renderer, query) {
                failures
                    .push("VST3 effect changed while its state was captured; retry save".into());
                return false;
            }
            let Some(result) = poll(query) else {
                return true;
            };
            match result {
                Ok(state) => {
                    if renderer.mark_effect_saved_state(query.target, state.clone()) {
                        let _ = events.send(EngineEvent::EffectPluginState {
                            project_id: query.project_id,
                            target: query.target,
                            instance_id: query.instance_id,
                            reference: query.reference.clone(),
                            state,
                        });
                    } else {
                        failures.push(
                            "VST3 effect disappeared before snapshot acknowledgement; retry save"
                                .into(),
                        );
                    }
                }
                Err(error) => failures.push(format!("{}: {error}", query.reference.name)),
            }
            false
        });
        self.queries.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    type StateQueryFixture = (
        EffectQuery<Vec<u8>>,
        crossbeam_channel::Sender<Result<Vec<u8>, String>>,
    );
    fn query(
        started: Instant,
    ) -> StateQueryFixture {
        let (sender, result) = crossbeam_channel::bounded(1);
        (
            EffectQuery {
                project_id: Uuid::new_v4(),
                target: EffectTarget {
                    node: crate::routing::MixerNode::Master,
                    effect: Uuid::new_v4(),
                },
                instance_id: Uuid::new_v4(),
                reference: PluginRef {
                    path: "effect.vst3".into(),
                    class_id: "Class".into(),
                    name: "Effect".into(),
                    state: vec![1],
                    parameters: Default::default(),
                },
                result,
                started,
            },
            sender,
        )
    }
    #[test]
    fn controller_timeout_and_disconnection_return_failures_without_blocking() {
        let (expired, _sender) = query(Instant::now() - Duration::from_secs(11));
        assert!(poll(&expired).unwrap().unwrap_err().contains("10 seconds"));
        let (disconnected, sender) = query(Instant::now());
        drop(sender);
        assert!(
            poll(&disconnected)
                .unwrap()
                .unwrap_err()
                .contains("disconnected")
        );
    }
    #[test]
    fn ready_state_has_priority_over_timeout_and_pending_is_nonblocking() {
        let (ready, sender) = query(Instant::now() - Duration::from_secs(11));
        sender.send(Ok(vec![4, 8])).unwrap();
        assert_eq!(poll(&ready).unwrap().unwrap(), vec![4, 8]);
        let (pending, _sender) = query(Instant::now());
        assert!(poll(&pending).is_none());
    }

    #[test]
    fn removed_instance_snapshot_fails_without_emitting_state_or_waiting_for_controller() {
        let directory = tempfile::tempdir().unwrap();
        let mut renderer =
            Renderer::new(crate::model::Project::new(), directory.path(), 48_000).unwrap();
        let (mut old, sender) = query(Instant::now());
        old.project_id = renderer.project.id;
        sender.send(Ok(vec![99])).unwrap();
        let mut snapshot = EffectSnapshot { queries: vec![old], ..Default::default() };
        let (events, received) = crossbeam_channel::unbounded();
        let mut failures = Vec::new();
        assert!(snapshot.poll(&mut renderer, &events, &mut failures));
        assert_eq!(failures.len(), 1);
        assert!(failures[0].contains("changed"));
        assert!(received.is_empty());
        assert!(renderer.project.master_effects.is_empty());
    }

    #[test]
    fn an_unloaded_bypassed_insert_retains_its_saved_state_without_blocking_capture() {
        let mut project = crate::model::Project::new();
        project.version = crate::model::MIXER_ROUTING_PROJECT_VERSION;
        let mut effect = crate::effects::AudioEffect::vst3(PluginRef {
            path: "Unavailable.vst3".into(), name: "Saved bypassed effect".into(),
            class_id: "00112233445566778899AABBCCDDEEFF".into(),
            state: vec![7, 5, 9], parameters: Default::default(),
        });
        effect.enabled = false;
        project.master_effects.push(effect);
        let directory = tempfile::tempdir().unwrap();
        let mut renderer = Renderer::new(project.clone(), directory.path(), 48_000).unwrap();
        let mut failures = Vec::new();
        let snapshot = EffectSnapshot::begin(&mut renderer, &mut failures, None);
        assert!(snapshot.queries.is_empty());
        assert!(failures.is_empty(), "{failures:?}");
        assert_eq!(renderer.project.master_effects, project.master_effects);
    }

    #[test]
    #[ignore = "Requires installed NOCTAVE_TEST_VST3_FX; no device or native editor is opened"]
    fn installed_effect_snapshot_acknowledges_same_live_instance_including_bypass() {
        let path = std::env::var("NOCTAVE_TEST_VST3_FX").expect("Set NOCTAVE_TEST_VST3_FX");
        let descriptor = crate::plugins::probe_descriptors(std::path::Path::new(&path))
            .unwrap()
            .into_iter()
            .find(crate::plugins::PluginDescriptor::is_effect)
            .expect("Audio effect class");
        let directory = tempfile::tempdir().unwrap();
        let mut project = crate::model::Project::new();
        project.version = crate::model::MIXER_ROUTING_PROJECT_VERSION;
        let effect = crate::effects::AudioEffect::vst3(PluginRef {
            path: descriptor.path.to_string_lossy().into_owned(),
            class_id: descriptor.class_id,
            name: descriptor.name,
            state: Vec::new(),
            parameters: Default::default(),
        });
        let target = EffectTarget {
            node: crate::routing::MixerNode::Master,
            effect: effect.id,
        };
        project.master_effects.push(effect);
        let mut renderer = Renderer::new(crate::model::Project::new(), directory.path(), 48_000).unwrap();
        renderer.live_inputs_active = true;
        renderer.set_project(project, directory.path()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let rack = renderer.effect_rack_mut(target.node).unwrap();
            let messages = rack.poll_loads();
            if rack.plugin(target.effect).is_some() {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "Effect did not become ready: {messages:?}"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
        let instance = renderer
            .effect_rack(target.node)
            .unwrap()
            .plugin(target.effect)
            .unwrap()
            .instance_id();
        renderer.stop();
        assert!(renderer.snapshot_waits_for_effects(None));
        assert!(!renderer.snapshot_waits_for_effects(Some(Uuid::new_v4())));
        while renderer.snapshot_waits_for_effects(None) {
            assert!(Instant::now() < deadline, "Effect did not finish resetting after Stop");
            renderer.effect_rack_mut(target.node).unwrap().poll_loads();
            std::thread::sleep(Duration::from_millis(2));
        }
        // Bypass preserves the loaded component and must not lose native editor
        // state merely because its audio processor is not currently audible.
        renderer.project.master_effects[0].enabled = false;
        let (events, received) = crossbeam_channel::unbounded();
        let mut failures = Vec::new();
        let mut snapshot = EffectSnapshot::begin(&mut renderer, &mut failures, None);
        while !snapshot.poll(&mut renderer, &events, &mut failures) {
            assert!(Instant::now() < deadline, "Effect state request stalled");
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(failures.is_empty(), "{failures:?}");
        let captured = received
            .try_iter()
            .find_map(|event| {
                if let EngineEvent::EffectPluginState {
                    target: actual,
                    instance_id,
                    state,
                    ..
                } = event
                {
                    assert_eq!(actual, target);
                    assert_eq!(instance_id, instance);
                    Some(state)
                } else {
                    None
                }
            })
            .expect("The live bypassed effect must be captured");
        assert!(!captured.is_empty());
        let rack = renderer.effect_rack(target.node).unwrap();
        assert_eq!(rack.plugin(target.effect).unwrap().instance_id(), instance);
        assert_eq!(rack.reference(target.effect).unwrap().state, captured);
        let crate::effects::EffectSettings::Vst3 { plugin } =
            &renderer.project.master_effects[0].settings
        else {
            panic!("VST effect");
        };
        assert_eq!(plugin.state, captured);
        assert!(plugin.parameters.is_empty());
    }

    #[test]
    #[ignore = "Requires installed NOCTAVE_TEST_VST3_FX; no device or native editor is opened"]
    fn installed_renderer_cross_rack_moves_keep_instance_and_unsaved_parameter() {
        use crate::effects::{AudioEffect, EffectSettings};
        use crate::routing::MixerNode;

        let path = std::env::var("NOCTAVE_TEST_VST3_FX").expect("Set NOCTAVE_TEST_VST3_FX");
        let descriptor = crate::plugins::probe_descriptors(std::path::Path::new(&path))
            .unwrap()
            .into_iter()
            .find(crate::plugins::PluginDescriptor::is_effect)
            .expect("Audio effect class");
        let directory = tempfile::tempdir().unwrap();
        let mut project = crate::model::Project::new();
        let track = project.add_track(crate::model::TrackKind::Audio);
        let bus = crate::routing::add_bus(&mut project, "Move destination").unwrap();
        let effect = AudioEffect::vst3(PluginRef {
            path: descriptor.path.to_string_lossy().into_owned(),
            class_id: descriptor.class_id,
            name: descriptor.name,
            state: Vec::new(),
            parameters: Default::default(),
        });
        let effect_id = effect.id;
        project.find_track_mut(track).unwrap().effects.push(effect);
        let mut renderer = Renderer::new(project.clone(), directory.path(), 48_000).unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let rack = renderer.effect_rack_mut(MixerNode::Track(track)).unwrap();
            let messages = rack.poll_loads();
            if rack.plugin(effect_id).is_some() {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "Effect did not become ready: {messages:?}"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
        let plugin = renderer
            .effect_rack_mut(MixerNode::Track(track))
            .unwrap()
            .plugin_mut(effect_id)
            .unwrap();
        let instance = plugin.instance_id();
        let parameters = plugin.parameters().unwrap();
        let parameter = parameters
            .iter()
            .find(|parameter| !parameter.read_only && parameter.step_count == 0)
            .or_else(|| parameters.iter().find(|parameter| !parameter.read_only))
            .expect("Installed fixture must expose a writable parameter");
        let parameter_id = parameter.id;
        let marker = if parameter.value > 0.5 { 0.0 } else { 1.0 };
        plugin.set_parameter(parameter_id, marker).unwrap();
        plugin.flush_pending_parameters().unwrap();
        let read_marker = |plugin: &crate::plugins::isolation::HostedEffect| {
            plugin
                .parameters()
                .unwrap()
                .into_iter()
                .find(|parameter| parameter.id == parameter_id)
                .expect("Original parameter")
                .value
        };
        assert!((read_marker(plugin) - marker).abs() < 0.02);
        // Deliberately leave the saved reference unchanged: re-instantiating
        // from project state would lose this native controller edit.
        let mut previous = MixerNode::Track(track);
        for (destination, enabled) in [
            (MixerNode::Bus(bus), true),
            (MixerNode::Master, false),
            (MixerNode::Track(track), true),
        ] {
            let source = match previous {
                MixerNode::Track(id) => &mut project.find_track_mut(id).unwrap().effects,
                MixerNode::Bus(id) => &mut project.routing.find_bus_mut(id).unwrap().effects,
                MixerNode::Master => &mut project.master_effects,
            };
            let mut moved = source.remove(
                source
                    .iter()
                    .position(|effect| effect.id == effect_id)
                    .unwrap(),
            );
            moved.enabled = enabled;
            match destination {
                MixerNode::Track(id) => project.find_track_mut(id).unwrap().effects.push(moved),
                MixerNode::Bus(id) => project
                    .routing
                    .find_bus_mut(id)
                    .unwrap()
                    .effects
                    .push(moved),
                MixerNode::Master => project.master_effects.push(moved),
            }
            renderer
                .set_project(project.clone(), directory.path())
                .unwrap();
            let plugin = renderer
                .effect_rack(destination)
                .unwrap()
                .plugin(effect_id)
                .expect("Cross-rack move must adopt the already live owner immediately");
            assert_eq!(
                plugin.instance_id(),
                instance,
                "Move {previous:?} -> {destination:?}"
            );
            assert!(
                (read_marker(plugin) - marker).abs() < 0.02,
                "Unsaved controller edit was reset during cross-rack move"
            );
            assert!(
                renderer
                    .effect_rack(previous)
                    .unwrap()
                    .plugin(effect_id)
                    .is_none()
            );
            let reference = crate::routing::effect_chain(&renderer.project, destination)
                .unwrap()
                .iter()
                .find(|effect| effect.id == effect_id)
                .unwrap();
            let EffectSettings::Vst3 { plugin } = &reference.settings else {
                panic!("VST effect");
            };
            assert!(
                plugin.state.is_empty() && plugin.parameters.is_empty(),
                "The test must exercise an unsaved native controller edit"
            );
            previous = destination;
        }
    }
}
