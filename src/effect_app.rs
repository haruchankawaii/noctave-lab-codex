//! Insert editing and asynchronous controller results, separate from instruments.
use super::*;
use noctave_lab::{
    effects::{AudioEffect, EffectSettings, MAX_EFFECTS},
    routing::{self, EffectTarget, MixerNode},
};

#[derive(Default)]
pub(super) struct EffectRuntime {
    project: Option<Uuid>,
    pub target: Option<EffectTarget>,
    reference: Option<model::PluginRef>,
    pub parameters: Vec<UiParameter>,
    pub editor_open: bool,
    pub sidechain_supported: bool,
    instance: Option<Uuid>,
    pub(super) pending_editors: HashMap<EffectTarget, (Uuid, model::PluginRef)>,
    editors: HashMap<EffectTarget, (Uuid, Uuid, model::PluginRef, bool)>,
    last_poll: Option<Instant>,
    last_edit: Option<(EffectTarget, u32, Instant)>,
}

pub(super) enum ToneCapture {
    Signature,
    Named(String),
    Update(Uuid),
}

pub(super) fn chain_mut(project: &mut Project, node: MixerNode) -> Option<&mut Vec<AudioEffect>> {
    match node {
        MixerNode::Track(id) => project.find_track_mut(id).map(|track| &mut track.effects),
        MixerNode::Bus(id) => project.routing.find_bus_mut(id).map(|bus| &mut bus.effects),
        MixerNode::Master => Some(&mut project.master_effects),
    }
}

pub(super) fn reference(project: &Project, target: EffectTarget) -> Option<&model::PluginRef> {
    routing::effect_chain(project, target.node)?
        .iter()
        .find(|effect| effect.id == target.effect)
        .and_then(|effect| {
            if let EffectSettings::Vst3 { plugin } = &effect.settings {
                Some(plugin)
            } else {
                None
            }
        })
}

pub(super) fn reference_mut(project: &mut Project, target: EffectTarget) -> Option<&mut model::PluginRef> {
    chain_mut(project, target.node)?
        .iter_mut()
        .find(|effect| effect.id == target.effect)
        .and_then(|effect| {
            if let EffectSettings::Vst3 { plugin } = &mut effect.settings {
                Some(plugin)
            } else {
                None
            }
        })
}

impl App {
    pub(super) fn automate_vst_parameter(&mut self, target: EffectTarget, parameter: u32, beat: f64) {
        use noctave_lab::automation::{AutomationCurve, AutomationTarget, ensure_lane_mut};
        if self.effect_edit_locked() || self.effect_controls.target != Some(target)
            || self.effect_controls.reference.as_ref() != reference(&self.ui.project, target)
        {
            return;
        }
        let Some(control) = self.effect_controls.parameters.iter()
            .find(|p| p.id == parameter && p.can_automate && !p.read_only).cloned() else { return };
        if reference(&self.ui.project, target).is_none() { return; }
        self.ui.checkpoint();
        let lanes = match target.node {
            MixerNode::Track(track) => &mut self.ui.project.find_track_mut(track).unwrap().automation,
            MixerNode::Bus(bus) => &mut self.ui.project.routing.find_bus_mut(bus).unwrap().automation,
            MixerNode::Master => &mut self.ui.project.master_automation,
        };
        for lane in &mut *lanes { lane.visible = false; }
        let lane = ensure_lane_mut(lanes, AutomationTarget::VstParameter { effect: target.effect, parameter });
        lane.parameter_name = Some(control.name.clone());
        lane.visible = true;
        lane.bypassed = false;
        let curve = if control.step_count > 0 { AutomationCurve::Step } else { AutomationCurve::Linear };
        lane.insert_or_update_point(beat, control.value as f32, curve, None);
        self.ui.project_changed();
        self.sync_needed = true;
        self.message = format!("Added a {} automation point at the playhead", control.name);
    }

    pub(super) fn add_guitar_di_track(&mut self, input: AudioInputSource) {
        if self.effect_edit_locked() {
            self.message = "Finish recording or rendering before adding a guitar track".into();
            return;
        }
        let mut effects = match noctave_lab::guitar_tones::load_signature(&self.signature_tone_path) {
            Ok(effects) => effects,
            Err(error) => {
                self.message = error;
                return;
            }
        };
        if let Err(error) = noctave_lab::guitar_tones::resolve_plugins(&mut effects, &self.directory) {
            self.message = error;
            return;
        }
        let mut project = self.ui.project.clone();
        if effects.iter().any(|effect| effect.kind() == noctave_lab::effects::EffectKind::Vst3) {
            project.version = project.version.max(model::MIXER_ROUTING_PROJECT_VERSION);
        }
        let id = project.add_track(TrackKind::Audio);
        let track = project.find_track_mut(id).unwrap();
        track.name = "Guitar DI".into();
        track.role = Some("guitar".into());
        track.audio_input = Some(input);
        track.armed = true;
        track.monitor = true;
        let first = effects[0].id; // Both factory and saved tones have a validated, nonempty rack.
        track.effects = effects;
        if let Err(error) = project.validate() {
            self.message = error;
            return;
        }
        self.ui.checkpoint();
        self.ui.project = project;
        self.ui.project_changed();
        self.ui.select_track(id);
        self.ui.prepare_audio_recording(id);
        self.ui.select_effect(MixerNode::Track(id), first);
        self.sync_needed = true;
        self.message = "Guitar DI armed with My Tone. Press R to start the take.".into();
    }

    pub(super) fn save_guitar_tone(&mut self, id: Uuid) {
        self.request_tone_capture(id, ToneCapture::Signature);
    }

    fn request_tone_capture(&mut self, track: Uuid, capture: ToneCapture) {
        if self.effect_edit_locked() {
            self.message = "Finish the current recording or state capture before saving a guitar tone".into();
            return;
        }
        let project = self.ui.project.id;
        let has_vst = self.ui.project.find_track(track).is_some_and(|t| t.effects.iter().any(|effect| matches!(effect.settings, EffectSettings::Vst3 { .. })));
        if has_vst && self.engine.is_some() {
            self.sync();
            self.snapshot = Some(SnapshotAction::GuitarTone { project, track, capture });
            self.engine.as_ref().unwrap().request_track_effect_states(track);
            self.message = "Capturing VST3 settings for the guitar tone…".into();
        } else {
            self.finish_tone_capture(project, track, capture);
        }
    }

    pub(super) fn finish_tone_capture(&mut self, project: Uuid, track: Uuid, capture: ToneCapture) {
        self.message = self.persist_tone_capture(project, track, capture).unwrap_or_else(|error| error);
    }

    fn persist_tone_capture(&mut self, project: Uuid, track: Uuid, capture: ToneCapture) -> Result<String, String> {
        use noctave_lab::guitar_tones::{self, ToneLibrary};
        if project != self.ui.project.id { return Err("The project changed during guitar tone capture".into()); }
        let mut rack = self.ui.project.find_track(track).filter(|track| track.kind == TrackKind::Audio)
            .ok_or("Choose an audio track with an effect rack")?.effects.clone();
        guitar_tones::resolve_plugins(&mut rack, &self.directory)?;
        let message = match capture {
            ToneCapture::Signature => {
                guitar_tones::save_signature(&self.signature_tone_path, &rack)?;
                "My Tone saved for all projects".into()
            }
            ToneCapture::Named(name) => {
                let mut library = ToneLibrary::load(&self.signature_tone_path)?;
                library.add(&name, &rack)?;
                library.save(&self.signature_tone_path)?;
                format!("Saved '{}' to the Guitar tone library", name.trim())
            }
            ToneCapture::Update(tone) => {
                let mut library = ToneLibrary::load(&self.signature_tone_path)?;
                library.update(tone, &rack)?;
                library.save(&self.signature_tone_path)?;
                "Saved the current rack to the selected tone".into()
            }
        };
        self.refresh_guitar_tones();
        Ok(message)
    }

    pub(super) fn refresh_guitar_tones(&mut self) {
        if let Ok(library) = noctave_lab::guitar_tones::ToneLibrary::load(&self.signature_tone_path) {
            self.show_guitar_tones(library);
        }
    }

    fn show_guitar_tones(&mut self, library: noctave_lab::guitar_tones::ToneLibrary) {
        self.ui.favorite_guitar_tone = library.favorite;
        self.ui.saved_guitar_tones = library.tones.into_iter().map(|tone| (tone.id, tone.name)).collect();
    }

    pub(super) fn manage_guitar_tones(&mut self, action: &noctave_lab::ui::GuitarToneAction) {
        if let Err(error) = self.edit_guitar_tones(action) {
            self.message = error;
        }
    }

    fn edit_guitar_tones(&mut self, action: &noctave_lab::ui::GuitarToneAction) -> Result<(), String> {
        use noctave_lab::{guitar_tones::ToneLibrary, ui::GuitarToneAction::*};
        match action {
            Save { track, name } => {
                self.request_tone_capture(*track, ToneCapture::Named(name.clone()));
                return Ok(());
            }
            Update { track, tone } => {
                self.request_tone_capture(*track, ToneCapture::Update(*tone));
                return Ok(());
            }
            _ => {}
        }
        let mut library = ToneLibrary::load(&self.signature_tone_path)?;
        let message = match action {
            Save { .. } | Update { .. } => unreachable!("Tone captures are dispatched before library edits"),
            Recall { track, tone } => {
                let effects = library.get(*tone).ok_or("The saved tone is unavailable")?.rack();
                self.cancel_pending_rhythm_preview(true);
                self.stop_idea_preview(true);
                self.apply_guitar_tone(*track, effects);
                return Ok(());
            }
            Favorite(tone) => {
                let name = &library.get(*tone).ok_or("The saved tone is unavailable")?.name;
                let message = format!("My Tone now recalls '{name}'");
                library.favorite = Some(*tone);
                message
            }
            Delete(tone) => {
                let original_len = library.tones.len();
                library.tones.retain(|entry| entry.id != *tone);
                if library.tones.len() == original_len {
                    return Err("The saved tone is unavailable".into());
                }
                if library.favorite == Some(*tone) {
                    library.favorite = None;
                }
                "Removed the saved tone".into()
            }
        };
        library.save(&self.signature_tone_path)?;
        self.show_guitar_tones(library);
        self.message = message;
        Ok(())
    }

    pub(super) fn apply_guitar_tone(&mut self, id: Uuid, mut chain: Vec<AudioEffect>) {
        if self.effect_edit_locked() {
            self.message = "Finish recording or rendering before changing the guitar tone".into();
            return;
        }
        if let Err(error) = noctave_lab::guitar_tones::resolve_plugins(&mut chain, &self.directory) {
            self.message = error;
            return;
        }
        let node = MixerNode::Track(id);
        let Some(track) = self
            .ui
            .project
            .find_track(id)
            .filter(|t| t.kind == TrackKind::Audio)
        else {
            self.message = "Select an audio track to apply a guitar tone".into();
            return;
        };
        // Keep automation and detector connections for matching insert slots.
        for (new, old) in chain.iter_mut().zip(&track.effects) {
            let compatible = match (&new.settings, &old.settings) {
                (EffectSettings::Vst3 { plugin: a }, EffectSettings::Vst3 { plugin: b }) => {
                    a.path == b.path && a.class_id.eq_ignore_ascii_case(&b.class_id)
                }
                _ => new.kind() == old.kind(),
            };
            if compatible {
                new.id = old.id;
            }
        }
        if chain == track.effects {
            self.message = "This guitar tone is already on the track".into();
            return;
        }
        let Some(first) = chain.first().map(|effect| effect.id) else {
            return;
        };
        let kept: HashSet<_> = chain.iter().map(|effect| effect.id).collect();
        let mut candidate = self.ui.project.clone();
        if chain.iter().any(|effect| effect.kind() == noctave_lab::effects::EffectKind::Vst3) {
            candidate.version = candidate.version.max(model::MIXER_ROUTING_PROJECT_VERSION);
        }
        let track = candidate.find_track_mut(id).unwrap();
        track.effects = chain;
        track.render_cache = None;
        track.region_caches.clear();
        track.automation.retain(|lane| lane.target.effect().is_none_or(|effect| kept.contains(&effect)));
        candidate.routing
            .sidechains
            .retain(|key| key.target.node != node || kept.contains(&key.target.effect));
        if let Err(error) = candidate.validate() {
            self.message = error;
            return;
        }
        self.ui.checkpoint();
        self.ui.project = candidate;
        self.ui.project_changed();
        self.ui.select_effect(node, first);
        self.sync_needed = true;
        self.message = "Guitar tone applied. Undo restores the previous rack.".into();
    }

    fn effect_edit_locked(&self) -> bool {
        self.composition_recording()
            || self.export_running
            || self.snapshot.is_some()
            || self.cache_runtime.locked()
            || self.audio_restart.is_some()
            || self.close_request.is_some()
            || self.closing
            || !self.freezing.is_empty()
    }

    pub(super) fn load_effect_plugin(
        &mut self,
        mut node: MixerNode,
        plugin: model::PluginRef,
        index: usize,
    ) {
        if self.effect_edit_locked() {
            self.message = "Finish recording, rendering or the state snapshot before inserting a plug-in effect".into();
            return;
        }
        if !self.plugins.iter().any(|descriptor| {
            descriptor.is_effect()
                && descriptor.path.to_string_lossy() == plugin.path
                && descriptor.class_id.eq_ignore_ascii_case(&plugin.class_id)
        }) {
            self.message = "Choose a scanned VST3 audio effect for the insert rack".into();
            return;
        }
        if routing::vst_effect_count(&self.ui.project) >= routing::MAX_VST_EFFECTS {
            self.message = format!(
                "A project supports up to {} VST3 inserts",
                routing::MAX_VST_EFFECTS
            );
            return;
        }
        let mut candidate = self.ui.project.clone();
        if let MixerNode::Track(id) = node
            && noctave_lab::external_drum_rack::shared_lane_source(&candidate, id).is_some()
        {
            match noctave_lab::external_drum_rack::ensure_audio_route(&mut candidate, id) {
                Ok(owner) => node = MixerNode::Track(owner),
                Err(error) => {
                    self.message = error;
                    return;
                }
            }
        }
        let Some(chain) = chain_mut(&mut candidate, node) else {
            return;
        };
        if chain.len() >= MAX_EFFECTS {
            self.message = format!("A rack supports up to {MAX_EFFECTS} effects");
            return;
        }
        let effect = AudioEffect::vst3(plugin.clone());
        let target = EffectTarget {
            node,
            effect: effect.id,
        };
        chain.insert(index.min(chain.len()), effect);
        candidate.version = candidate.version.max(model::MIXER_ROUTING_PROJECT_VERSION);
        if let Err(error) = candidate.validate() {
            self.message = error;
            return;
        }
        self.ui.checkpoint();
        self.ui.project = candidate;
        self.ui.project_changed();
        self.ui.select_effect(node, target.effect);
        if self.effect_controls.project != Some(self.ui.project.id) {
            self.effect_controls = EffectRuntime {
                project: Some(self.ui.project.id),
                ..Default::default()
            };
        }
        self.effect_controls
            .pending_editors
            .insert(target, (self.ui.project.id, plugin));
        self.effect_controls.last_poll = None;
        self.sync_needed = true;
        self.message = "Loading audio effect in background…".into();
    }

    pub(super) fn open_effect_editor(&mut self, target: EffectTarget) {
        if self.effect_edit_locked() {
            self.message = "Finish recording, rendering or the state snapshot before opening the effect editor".into();
            return;
        }
        let Some(plugin) = reference(&self.ui.project, target).cloned() else {
            return;
        };
        let Some(engine) = &self.engine else {
            self.message = "Open Audio settings to enable the effect editor".into();
            return;
        };
        if self.effect_controls.project != Some(self.ui.project.id) {
            self.effect_controls = EffectRuntime {
                project: Some(self.ui.project.id),
                ..Default::default()
            };
        }
        self.effect_controls
            .pending_editors
            .insert(target, (self.ui.project.id, plugin.clone()));
        engine.request_effect_parameters(target, plugin);
        self.effect_controls.last_poll = None;
        self.message = "Waiting for the effect's native controls…".into();
    }

    pub(super) fn set_effect_parameter(&mut self, target: EffectTarget, id: u32, value: f64) {
        if self.effect_edit_locked()
            || !value.is_finite()
            || !(0.0..=1.0).contains(&value)
            || self.effect_controls.target != Some(target)
            || self.effect_controls.project != Some(self.ui.project.id)
            || self.effect_controls.reference.as_ref() != reference(&self.ui.project, target)
            || !self
                .effect_controls
                .parameters
                .iter()
                .any(|parameter| parameter.id == id && !parameter.read_only)
        {
            return;
        }
        let Some(old) = reference(&self.ui.project, target).cloned() else {
            return;
        };
        if old.parameters.get(&id) == Some(&value) {
            return;
        }
        let same_gesture = self
            .effect_controls
            .last_edit
            .is_some_and(|(last, parameter, when)| {
                last == target && parameter == id && when.elapsed() < Duration::from_millis(500)
            });
        if !same_gesture {
            self.ui.checkpoint();
        }
        let Some(plugin) = reference_mut(&mut self.ui.project, target) else {
            return;
        };
        plugin.parameters.insert(id, value);
        self.effect_controls.reference = Some(plugin.clone());
        self.effect_controls.last_edit = Some((target, id, Instant::now()));
        if let Some(parameter) = self
            .effect_controls
            .parameters
            .iter_mut()
            .find(|parameter| parameter.id == id)
        {
            parameter.value = value;
            parameter.display = format!("{value:.3}");
        }
        if let Some(engine) = &self.engine {
            engine.set_effect_parameter(target, old, id, value);
        }
        self.ui.project_changed();
        self.sync_needed = true;
    }

    pub(super) fn refresh_effect_controls(&mut self) {
        let project_id = self.ui.project.id;
        if self.effect_controls.project != Some(project_id) {
            self.effect_controls = EffectRuntime {
                project: Some(project_id),
                ..Default::default()
            };
        }
        self.effect_controls
            .pending_editors
            .retain(|target, (project, saved)| {
                *project == project_id && reference(&self.ui.project, *target) == Some(saved)
            });
        self.effect_controls
            .editors
            .retain(|target, (project, _, saved, _)| {
                *project == project_id && reference(&self.ui.project, *target) == Some(saved)
            });
        if self
            .effect_controls
            .editors
            .values()
            .any(|(_, _, _, open)| *open)
        {
            self.cache_activity();
        }
        let target = self.ui.effect_parameter_target();
        let saved = target.and_then(|target| reference(&self.ui.project, target));
        let changed = self.effect_controls.target != target
            || self.effect_controls.reference.as_ref() != saved;
        if changed {
            self.effect_controls.target = target;
            self.effect_controls.reference = saved.cloned();
            self.effect_controls.parameters.clear();
            self.effect_controls.instance = None;
            self.effect_controls.editor_open = target
                .and_then(|target| self.effect_controls.editors.get(&target))
                .is_some_and(|(_, _, _, open)| *open);
            self.effect_controls.sidechain_supported = false;
            self.effect_controls.last_poll = None;
        }
        if self.effect_controls.last_poll.is_some_and(|last| {
            last.elapsed()
                < Duration::from_millis(if self.effect_controls.pending_editors.is_empty() {
                    2000
                } else {
                    500
                })
        }) {
            return;
        }
        if let Some(engine) = &self.engine {
            if let (Some(target), Some(saved)) = (target, saved) {
                engine.request_effect_parameters(target, saved.clone());
            }
            for (pending, (_, saved)) in &self.effect_controls.pending_editors {
                if Some(*pending) != target {
                    engine.request_effect_parameters(*pending, saved.clone());
                }
            }
        }
        self.effect_controls.last_poll = Some(Instant::now());
    }

    pub(super) fn close_effect_editors(&mut self) {
        if let Some(engine) = &self.engine {
            for (target, saved) in effect_references(&self.ui.project) {
                engine.close_effect_editor(target, saved.clone());
            }
        }
        self.effect_controls.pending_editors.clear();
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn effect_parameters(
        &mut self,
        project_id: Uuid,
        target: EffectTarget,
        instance_id: Uuid,
        saved: model::PluginRef,
        values: Vec<plugins::ParameterInfo>,
        sidechain_supported: bool,
        editor_open: bool,
    ) {
        if self.ui.project.id != project_id || reference(&self.ui.project, target) != Some(&saved) {
            return;
        }
        if !self.effect_edit_locked()
            && self.effect_controls.pending_editors.get(&target)
                == Some(&(project_id, saved.clone()))
        {
            self.effect_controls.pending_editors.remove(&target);
            if let Some(engine) = &self.engine {
                engine.open_effect_editor(target, saved.clone());
            }
        }
        self.effect_editor_state(project_id, target, instance_id, saved.clone(), editor_open);
        if self.ui.effect_parameter_target() != Some(target) {
            return;
        }
        self.effect_controls.project = Some(project_id);
        self.effect_controls.target = Some(target);
        self.effect_controls.reference = Some(saved);
        self.effect_controls.instance = Some(instance_id);
        self.effect_controls.sidechain_supported = sidechain_supported;
        self.effect_controls.parameters = values
            .into_iter()
            .map(|parameter| UiParameter {
                id: parameter.id,
                name: parameter.name,
                value: parameter.value,
                read_only: parameter.read_only,
                can_automate: parameter.can_automate,
                step_count: parameter.step_count,
                pending: false,
                default_value: parameter.default,
                display: parameter.display,
                unit: parameter.unit,
            })
            .collect();
    }

    pub(super) fn effect_editor_state(
        &mut self,
        project_id: Uuid,
        target: EffectTarget,
        instance_id: Uuid,
        saved: model::PluginRef,
        open: bool,
    ) {
        if self.ui.project.id != project_id || reference(&self.ui.project, target) != Some(&saved) {
            return;
        }
        self.effect_controls
            .editors
            .insert(target, (project_id, instance_id, saved, open));
        if self.effect_controls.target == Some(target) {
            self.effect_controls.editor_open = open;
        }
        if open {
            self.cache_activity();
        }
    }

    pub(super) fn effect_plugin_state(
        &mut self,
        project_id: Uuid,
        target: EffectTarget,
        _instance_id: Uuid,
        saved: model::PluginRef,
        state: Vec<u8>,
    ) {
        if self.ui.project.id != project_id || reference(&self.ui.project, target) != Some(&saved) {
            return;
        }
        let Some(plugin) = reference_mut(&mut self.ui.project, target) else {
            return;
        };
        let changed = plugin.state != state || !plugin.parameters.is_empty();
        plugin.state = state;
        plugin.parameters.clear();
        if changed {
            self.ui.project_changed();
        }
    }
}

fn effect_references(project: &Project) -> Vec<(EffectTarget, &model::PluginRef)> {
    let nodes = project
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
        .chain(std::iter::once(MixerNode::Master));
    nodes
        .flat_map(|node| {
            routing::effect_chain(project, node)
                .unwrap_or_default()
                .iter()
                .filter_map(move |effect| {
                    if let EffectSettings::Vst3 { plugin } = &effect.settings {
                        Some((
                            EffectTarget {
                                node,
                                effect: effect.id,
                            },
                            plugin,
                        ))
                    } else {
                        None
                    }
                })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn descriptor() -> plugins::PluginDescriptor {
        plugins::PluginDescriptor {
            path: "offline-effect.vst3".into(),
            class_id: "00112233445566778899AABBCCDDEEFF".into(),
            name: "Offline effect".into(),
            vendor: "Test".into(),
            category: "Fx|Dynamics".into(),
        }
    }
    fn plugin() -> model::PluginRef {
        let descriptor = descriptor();
        model::PluginRef {
            path: descriptor.path.to_string_lossy().into_owned(),
            class_id: descriptor.class_id,
            name: descriptor.name,
            state: vec![3, 5],
            parameters: Default::default(),
        }
    }

    #[test]
    fn named_guitar_tones_keep_the_legacy_rack_and_recall_the_new_favorite() {
        use noctave_lab::{effects::EffectKind, ui::GuitarToneAction};
        let directory = tempfile::tempdir().unwrap();
        let mut app = crate::tests::offline_app(directory.path());
        let track = app.ui.project.add_track(TrackKind::Audio);
        let legacy = noctave_lab::guitar_tones::metalcore_di();
        std::fs::write(&app.signature_tone_path, serde_json::to_vec(&legacy).unwrap()).unwrap();
        let gain = AudioEffect::new(EffectKind::Gain);
        app.ui.project.find_track_mut(track).unwrap().effects = vec![gain.clone()];
        app.perform(UiAction::GuitarTones(GuitarToneAction::Save { track, name: "Clean".into() }));
        assert_eq!(app.ui.saved_guitar_tones.len(), 2);
        let clean = app.ui.saved_guitar_tones[1].0;
        assert_eq!(app.ui.favorite_guitar_tone, Some(Uuid::nil()));
        app.perform(UiAction::GuitarTones(GuitarToneAction::Favorite(clean)));
        let mut reopened = crate::tests::offline_app(directory.path());
        let another = reopened.ui.project.add_track(TrackKind::Audio);
        reopened.perform(UiAction::RecallSignatureTone { track: another });
        let effect = &reopened.ui.project.find_track(another).unwrap().effects[0];
        assert_eq!(effect.settings, gain.settings);
        assert_ne!(effect.id, gain.id);
        reopened.perform(UiAction::GuitarTones(GuitarToneAction::Recall { track: another, tone: Uuid::nil() }));
        assert_eq!(reopened.ui.project.find_track(another).unwrap().effects.len(), legacy.len());
        assert!(reopened.ui.undo());
        assert_eq!(reopened.ui.project.find_track(another).unwrap().effects[0].kind(), EffectKind::Gain);
    }

    #[test]
    fn signature_tone_crosses_projects_and_one_undo_restores_the_previous_routing() {
        use noctave_lab::automation::{AutomationLane, AutomationTarget};
        use noctave_lab::effects::EffectKind;

        let dir = tempfile::tempdir().unwrap();
        let mut source = crate::tests::offline_app(dir.path());
        let guitar = source.ui.project.add_track(TrackKind::Audio);
        let mut focus = AudioEffect::new(EffectKind::GuitarFocus);
        focus.enabled = false;
        let mut gain = AudioEffect::new(EffectKind::Gain);
        gain.settings = EffectSettings::Gain { gain_db: -3.5 };
        source.ui.project.find_track_mut(guitar).unwrap().effects =
            vec![focus.clone(), gain.clone()];
        source.perform(UiAction::SaveSignatureTone { track: guitar });
        assert!(source.signature_tone_path.is_file());
        assert!(!source.ui.can_undo());

        let mut app = crate::tests::offline_app(&dir.path().join("another-session"));
        app.signature_tone_path = source.signature_tone_path;
        let key = app.ui.project.add_track(TrackKind::Audio);
        let guitar = app.ui.project.add_track(TrackKind::Audio);
        let old_focus = AudioEffect::new(EffectKind::GuitarFocus);
        let old_comp = AudioEffect::new(EffectKind::Compressor);
        let node = MixerNode::Track(guitar);
        let track = app.ui.project.find_track_mut(guitar).unwrap();
        track.effects = vec![old_focus.clone(), old_comp.clone()];
        for effect in [old_focus.id, old_comp.id] {
            track
                .automation
                .push(AutomationLane::new(AutomationTarget::FxMix { effect }));
        }
        routing::set_sidechain(
            &mut app.ui.project,
            routing::SidechainRoute::new(
                MixerNode::Track(key),
                EffectTarget {
                    node,
                    effect: old_comp.id,
                },
            ),
        )
        .unwrap();
        let before = serde_json::to_value(&app.ui.project).unwrap();

        app.perform(UiAction::RecallSignatureTone { track: guitar });
        app.ui.project.validate().unwrap();
        let track = app.ui.project.find_track(guitar).unwrap();
        assert_eq!(track.effects.len(), 2);
        assert_eq!(track.effects[0].id, old_focus.id);
        assert!(!track.effects[0].enabled);
        assert_eq!(track.effects[1].settings, gain.settings);
        assert_ne!(track.effects[1].id, gain.id);
        assert_eq!(track.automation.len(), 1);
        assert_eq!(
            track.automation[0].target,
            AutomationTarget::FxMix {
                effect: old_focus.id
            }
        );
        assert!(app.ui.project.routing.sidechains.is_empty());
        assert!(app.sync_needed);
        app.perform(UiAction::RecallSignatureTone { track: guitar });
        assert!(app.ui.undo());
        assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), before);
        assert!(!app.ui.can_undo());
    }

    #[test]
    fn guitar_di_track_arms_the_chosen_input_with_my_tone_and_waits_for_record() {
        use noctave_lab::effects::EffectKind;

        let dir = tempfile::tempdir().unwrap();
        let mut app = crate::tests::offline_app(dir.path());
        let vocal = app.ui.project.add_track(TrackKind::Audio);
        app.ui.project.find_track_mut(vocal).unwrap().armed = true;
        app.playback_start = 8.0;
        let preset = [AudioEffect::new(EffectKind::Overdrive)];
        noctave_lab::guitar_tones::save_signature(&app.signature_tone_path, &preset).unwrap();
        let before = serde_json::to_value(&app.ui.project).unwrap();
        let add = UiAction::AddGuitarDiTrack {
            input: AudioInputSource::Mono2,
        };
        app.perform(add.clone());
        app.ui.project.validate().unwrap();
        let guitar = app.ui.selected_track.unwrap();
        let track = app.ui.project.find_track(guitar).unwrap();
        assert!(track.armed && track.monitor);
        assert!(track.clips.is_empty());
        assert_eq!(track.effects.len(), 1);
        assert_eq!(track.effects[0].settings, preset[0].settings);
        assert_ne!(track.effects[0].id, preset[0].id);
        assert_eq!(
            app.ui.effect_parameter_target().unwrap().effect,
            track.effects[0].id
        );
        let targets = app.audio_recording_targets();
        assert_eq!(targets.len(), 2);
        assert!(
            targets
                .iter()
                .any(|t| t.track_id == vocal && t.input_source == AudioInputSource::Mono1)
        );
        assert!(
            targets
                .iter()
                .any(|t| t.track_id == guitar && t.input_source == AudioInputSource::Mono2)
        );
        assert_eq!(app.playback_start, 8.0);
        assert!(!app.composition_recording());
        assert!(app.ui.undo());
        assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), before);

        std::fs::write(&app.signature_tone_path, b"[]").unwrap();
        app.perform(add);
        assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), before);
        assert!(!app.ui.can_undo());
    }

    #[test]
    fn signature_tone_errors_preserve_the_project_and_last_saved_tone() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = crate::tests::offline_app(dir.path());
        let guitar = app.ui.project.add_track(TrackKind::Audio);
        app.perform(UiAction::RecallSignatureTone { track: guitar }); // first use
        assert_eq!(app.ui.project.find_track(guitar).unwrap().effects.len(), 2);
        app.perform(UiAction::SaveSignatureTone { track: guitar });
        let saved = std::fs::read(&app.signature_tone_path).unwrap();
        app.ui.project.find_track_mut(guitar).unwrap().effects = vec![AudioEffect::vst3(plugin())];
        app.perform(UiAction::SaveSignatureTone { track: guitar });
        assert!(app.message.contains("VST3"));
        assert_eq!(std::fs::read(&app.signature_tone_path).unwrap(), saved);
        let before = serde_json::to_value(&app.ui.project).unwrap();
        app.export_running = true;
        app.perform(UiAction::RecallSignatureTone { track: guitar });
        assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), before);
        app.export_running = false;
        std::fs::write(&app.signature_tone_path, b"{").unwrap();
        app.perform(UiAction::RecallSignatureTone { track: guitar });
        assert!(app.message.contains("Invalid My Tone"));
        assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), before);
    }

    #[test]
    fn guitar_tone_recalls_vst_state_in_another_directory_with_independent_ids() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("offline-effect.vst3");
        std::fs::write(&path, []).unwrap();
        let mut app = crate::tests::offline_app(dir.path());
        let guitar = app.ui.project.add_track(TrackKind::Audio);
        let mut effect = AudioEffect::vst3(plugin());
        effect.enabled = false;
        app.ui.project.find_track_mut(guitar).unwrap().effects = vec![effect.clone()];
        app.perform(UiAction::SaveSignatureTone { track: guitar });
        let mut other = crate::tests::offline_app(&dir.path().join("another-project"));
        other.signature_tone_path = app.signature_tone_path;
        let guitar = other.ui.project.add_track(TrackKind::Audio);
        other.perform(UiAction::RecallSignatureTone { track: guitar });
        let recalled = &other.ui.project.find_track(guitar).unwrap().effects[0];
        let EffectSettings::Vst3 { plugin } = &recalled.settings else { panic!("Expected VST3 insert") };
        assert_eq!(Path::new(&plugin.path), path);
        assert_eq!(plugin.state, [3, 5]);
        assert!(!recalled.enabled);
        assert_ne!(recalled.id, effect.id);
    }
    #[test]
    fn insert_track_bus_master_is_one_undo_and_opaque_states_survive() {
        let directory = tempfile::tempdir().unwrap();
        for kind in 0..3 {
            let mut app = crate::tests::offline_app(directory.path());
            app.plugins.push(descriptor());
            let track = app.ui.project.add_track(TrackKind::Audio);
            let node = match kind {
                0 => MixerNode::Track(track),
                1 => MixerNode::Bus(routing::add_bus(&mut app.ui.project, "Return").unwrap()),
                _ => MixerNode::Master,
            };
            let before = serde_json::to_value(&app.ui.project).unwrap();
            app.load_effect_plugin(node, plugin(), usize::MAX);
            let inserted = routing::effect_chain(&app.ui.project, node).unwrap();
            assert_eq!(inserted.len(), 1);
            assert_eq!(
                reference(
                    &app.ui.project,
                    EffectTarget {
                        node,
                        effect: inserted[0].id
                    }
                ),
                Some(&plugin())
            );
            assert_eq!(
                app.ui.effect_parameter_target().map(|target| target.node),
                Some(node)
            );
            crate::tests::undo_project_for_test(&mut app);
            assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), before);
        }
    }
    #[test]
    fn late_effect_snapshot_cannot_overwrite_changed_slot_or_project() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = crate::tests::offline_app(directory.path());
        app.plugins.push(descriptor());
        app.load_effect_plugin(MixerNode::Master, plugin(), 0);
        let target = app.ui.effect_parameter_target().unwrap();
        let project = app.ui.project.id;
        reference_mut(&mut app.ui.project, target)
            .unwrap()
            .parameters
            .insert(4, 0.7);
        let before = reference(&app.ui.project, target).unwrap().clone();
        app.effect_plugin_state(project, target, Uuid::new_v4(), plugin(), vec![9]);
        assert_eq!(reference(&app.ui.project, target), Some(&before));
        app.effect_plugin_state(
            Uuid::new_v4(),
            target,
            Uuid::new_v4(),
            before.clone(),
            vec![9],
        );
        assert_eq!(reference(&app.ui.project, target), Some(&before));
        app.effect_plugin_state(project, target, Uuid::new_v4(), before, vec![9]);
        assert_eq!(reference(&app.ui.project, target).unwrap().state, vec![9]);
        assert!(
            reference(&app.ui.project, target)
                .unwrap()
                .parameters
                .is_empty()
        );
    }
    #[test]
    fn effect_load_rejects_instruments_and_state_snapshot_lock_without_mutation() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = crate::tests::offline_app(directory.path());
        let mut instrument = descriptor();
        instrument.category = "Instrument|Synth".into();
        app.plugins.push(instrument);
        let before = serde_json::to_value(&app.ui.project).unwrap();
        app.load_effect_plugin(MixerNode::Master, plugin(), 0);
        assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), before);
        app.plugins[0] = descriptor();
        app.snapshot = Some(SnapshotAction::Save(directory.path().join("pending.json")));
        app.load_effect_plugin(MixerNode::Master, plugin(), 0);
        assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), before);
    }

    #[test]
    fn parameters_require_current_slot_writable_known_id_and_normalized_value() {
        let directory = tempfile::tempdir().unwrap();
        let mut app = crate::tests::offline_app(directory.path());
        app.plugins.push(descriptor());
        app.load_effect_plugin(MixerNode::Master, plugin(), 0);
        let target = app.ui.effect_parameter_target().unwrap();
        let parameter = |id, read_only| plugins::ParameterInfo {
            id,
            name: "Mix".into(),
            unit: "%".into(),
            value: 0.5,
            min: 0.0,
            max: 1.0,
            default: 0.5,
            step_count: 0,
            read_only,
            can_automate: true,
            display: "50".into(),
        };
        app.effect_parameters(
            app.ui.project.id,
            target,
            Uuid::new_v4(),
            plugin(),
            vec![parameter(1, true), parameter(2, false)],
            true,
            false,
        );
        let before = serde_json::to_value(&app.ui.project).unwrap();
        for (id, value) in [(1, 0.3), (99, 0.3), (2, f64::NAN), (2, 1.1)] {
            app.set_effect_parameter(target, id, value);
            assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), before);
        }
        app.set_effect_parameter(target, 2, 0.25);
        app.set_effect_parameter(target, 2, 0.3);
        assert_eq!(
            reference(&app.ui.project, target)
                .unwrap()
                .parameters
                .get(&2),
            Some(&0.3)
        );
        crate::tests::undo_project_for_test(&mut app);
        assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), before);
        reference_mut(&mut app.ui.project, target).unwrap().class_id = "Changed effect".into();
        let replaced = serde_json::to_value(&app.ui.project).unwrap();
        app.set_effect_parameter(target, 2, 0.75);
        assert_eq!(serde_json::to_value(&app.ui.project).unwrap(), replaced);
    }

    #[test]
    fn all_effect_reference_snapshot_targets_cover_disabled_track_bus_and_master() {
        let mut project = Project::new();
        let track = project.add_track(TrackKind::Audio);
        let bus = routing::add_bus(&mut project, "Group").unwrap();
        for node in [
            MixerNode::Track(track),
            MixerNode::Bus(bus),
            MixerNode::Master,
        ] {
            let mut effect = AudioEffect::vst3(plugin());
            effect.enabled = false;
            chain_mut(&mut project, node).unwrap().push(effect);
        }
        let targets = effect_references(&project);
        assert_eq!(targets.len(), 3);
        assert!(targets.iter().all(|(_, saved)| **saved == plugin()));
    }
}
