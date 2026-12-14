//! Ordered native/VST3 inserts. Native histories and VST component identities
//! follow the saved effect ID, including when the rack is reordered.
use super::BLOCK;
use crate::automation::{AutomationLane, AutomationTarget};
use crate::dsp::EffectChain;
use crate::effects::{AudioEffect, EffectSettings};
use crate::model::PluginRef;
use crate::plugins::{PluginDescriptor, isolation::HostedEffect as PluginEffect};
use crossbeam_channel::{Receiver, TryRecvError, bounded};
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};
use uuid::Uuid;

pub(super) struct AudioRack {
    rate: u32,
    entries: Vec<Entry>,
    messages: Vec<String>,
    key: [[f32; 2]; BLOCK],
    dry_buf: [[f32; 2]; BLOCK],
    mix_buf: [f32; BLOCK],
    strict: bool,
}

struct Entry {
    effect: AudioEffect,
    processor: Insert,
}

/// Opaque owning handoff between racks in the same project transaction. Native
/// editor/controller ownership and in-flight load/reset work move together.
pub(super) struct RackTransfer(Entry);

enum Insert {
    Native(EffectChain),
    External(Box<External>),
}

struct External {
    reference: PluginRef,
    path: PathBuf,
    meter: [u8; 2],
    ready: Option<Loaded>,
    pending: Option<Pending>,
    failed: bool,
}

struct Loaded {
    plugin: PluginEffect,
    base_state: Vec<u8>,
    applied: PluginRef,
    meter: [u8; 2],
}

struct Pending {
    cancel: Arc<AtomicBool>,
    result: Receiver<Result<Loaded, String>>,
    kind: PendingKind,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PendingKind {
    Restore,
    Reset,
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}

impl AudioRack {
    pub fn new(rate: u32) -> Self {
        Self {
            rate,
            entries: Vec::new(),
            messages: Vec::new(),
            key: [[0.0; 2]; BLOCK],
            dry_buf: [[0.0; 2]; BLOCK],
            mix_buf: [1.0; BLOCK],
            strict: false,
        }
    }

    /// Project changes do not construct native components on the live render
    /// worker. Only an edited insert is bypassed during its background restore.
    pub fn update(
        &mut self,
        effects: &[AudioEffect],
        directory: &Path,
        live: bool,
        meter: [u8; 2],
    ) -> Result<(), String> {
        crate::effects::validate_chain(effects)?;
        self.strict = !live;
        let mut previous = std::mem::take(&mut self.entries);
        let mut next = Vec::with_capacity(effects.len());
        for effect in effects {
            let prior = previous
                .iter()
                .position(|entry| entry.effect.id == effect.id)
                .map(|index| previous.remove(index));
            let processor = if let EffectSettings::Vst3 { plugin } = &effect.settings {
                let path = resolve(directory, &plugin.path);
                let mut external = match prior {
                    Some(Entry {
                        processor: Insert::External(external),
                        ..
                    }) if external.path == path && same_class(&external.reference, plugin) => {
                        external
                    }
                    _ => Box::new(External {
                        reference: plugin.clone(),
                        path: path.clone(),
                        meter,
                        ready: None,
                        pending: None,
                        failed: false,
                    }),
                };
                if external.reference != *plugin || external.meter != meter {
                    // Cancel results prepared from obsolete settings. A ready
                    // component is reused by the new restore rather than reloaded.
                    // A seek reset changes only DSP history. Parameter edits
                    // received during it can be applied to its same component
                    // after publication without restoring a preset or factory.
                    let incompatible = external.pending.as_ref().is_some_and(|pending| {
                        pending.kind == PendingKind::Restore
                            || external.reference.state != plugin.state
                            || external
                                .reference
                                .parameters
                                .keys()
                                .any(|id| !plugin.parameters.contains_key(id))
                    });
                    if incompatible {
                        external.pending = None;
                    }
                    external.failed = false;
                }
                external.reference = plugin.clone();
                external.path = path;
                external.meter = meter;
                if effect.enabled && !external.failed && external.pending.is_none() {
                    let needs_restore = external.ready.as_ref().is_none_or(|loaded| {
                        loaded.applied.state != plugin.state
                            || loaded
                                .applied
                                .parameters
                                .keys()
                                .any(|id| !plugin.parameters.contains_key(id))
                    });
                    if needs_restore {
                        let ready = external.ready.take();
                        if live {
                            match Pending::spawn(
                                plugin.clone(),
                                external.path.clone(),
                                self.rate,
                                meter,
                                ready,
                            ) {
                                Ok(pending) => {
                                    external.pending = Some(pending);
                                    self.messages
                                        .push(format!("Loading effect {}…", plugin.name));
                                }
                                Err(error) => {
                                    external.failed = true;
                                    self.messages
                                        .push(format!("{} is bypassed: {error}", plugin.name));
                                }
                            }
                        } else {
                            match load(
                                plugin,
                                &external.path,
                                self.rate,
                                meter,
                                ready,
                                &AtomicBool::new(false),
                            ) {
                                Ok(loaded) => external.ready = Some(loaded),
                                Err(error) => return Err(format!("{}: {error}", plugin.name)),
                            }
                        }
                    } else if let Some(loaded) = &mut external.ready {
                        let result = apply_parameter_changes(loaded, plugin, meter);
                        if let Err(error) = result {
                            if live {
                                external.failed = true;
                                self.messages
                                    .push(format!("{} is bypassed: {error}", plugin.name));
                            } else {
                                return Err(format!("{}: {error}", plugin.name));
                            }
                        }
                    }
                }
                Insert::External(external)
            } else {
                let mut chain = match prior {
                    Some(Entry {
                        processor: Insert::Native(chain),
                        ..
                    }) => chain,
                    _ => EffectChain::new(self.rate),
                };
                chain.update(std::slice::from_ref(effect));
                Insert::Native(chain)
            };
            next.push(Entry {
                effect: effect.clone(),
                processor,
            });
        }
        self.entries = next;
        Ok(())
    }

    /// Drain prepared instances and native-owner messages outside a DSP block.
    pub fn poll(&mut self) -> Vec<String> {
        for entry in &mut self.entries {
            let Insert::External(external) = &mut entry.processor else {
                continue;
            };
            let result =
                external
                    .pending
                    .as_ref()
                    .and_then(|pending| match pending.result.try_recv() {
                        Ok(result) => Some(result),
                        Err(TryRecvError::Empty) => None,
                        Err(TryRecvError::Disconnected) => {
                            Some(Err("Effect loader stopped before completing".into()))
                        }
                    });
            if let Some(result) = result {
                let resetting = external
                    .pending
                    .as_ref()
                    .is_some_and(|pending| pending.kind == PendingKind::Reset);
                external.pending = None;
                let result = result.and_then(|mut loaded| {
                    apply_parameter_changes(&mut loaded, &external.reference, external.meter)?;
                    Ok(loaded)
                });
                match result {
                    Ok(loaded) => {
                        external.ready = Some(loaded);
                        external.failed = false;
                        if !resetting {
                            self.messages
                                .push(format!("Effect {} is ready", external.reference.name));
                        }
                    }
                    Err(error) => {
                        external.failed = true;
                        self.messages
                            .push(format!("{} is bypassed: {error}", external.reference.name));
                    }
                }
            }
            if let Some(loaded) = &mut external.ready
                && !external.failed
                && let Err(error) = loaded.plugin.service_editor()
            {
                external.failed = true;
                self.messages
                    .push(format!("{} is bypassed: {error}", external.reference.name));
            }
        }
        std::mem::take(&mut self.messages)
    }

    pub fn poll_loads(&mut self) -> Vec<String> {
        self.poll()
    }

    /// The callback fills detector samples for this insert ID. Returning true
    /// for a silent connected source differs from selecting the internal input.
    #[allow(clippy::too_many_arguments)]
    pub fn process(
        &mut self,
        frames: &mut [[f32; 2]],
        fill_key: impl FnMut(Uuid, &mut [[f32; 2]]) -> bool,
        bpm: f64,
        sample_position: i64,
        beat: f64,
        playing: bool,
    ) -> Result<(), String> {
        self.process_with_automation(frames, fill_key, &[], &[], bpm, sample_position, beat, playing)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn process_with_automation(
        &mut self,
        frames: &mut [[f32; 2]],
        mut fill_key: impl FnMut(Uuid, &mut [[f32; 2]]) -> bool,
        lanes: &[AutomationLane],
        beats: &[f64],
        bpm: f64,
        sample_position: i64,
        beat: f64,
        playing: bool,
    ) -> Result<(), String> {
        if frames.len() > BLOCK {
            return Err("Effect rack block exceeds prepared storage".into());
        }
        if !lanes.is_empty() && beats.len() != frames.len() {
            return Err("Effect automation needs one beat position per frame".into());
        }
        if frames.is_empty() {
            return Ok(());
        }
        let n = frames.len();
        for entry in &mut self.entries {
            if !entry.effect.enabled {
                continue;
            }
            let active = |target| lanes.iter().find(|lane| {
                lane.target == target && !lane.bypassed && !lane.points.is_empty()
            });
            let mix = active(AutomationTarget::FxMix { effect: entry.effect.id });
            if let Some(lane) = mix {
                for (value, &beat) in self.mix_buf[..n].iter_mut().zip(beats) {
                    *value = lane.value_at(beat, 1.0);
                }
                self.dry_buf[..n].copy_from_slice(frames);
            }
            self.key[..n].fill([0.0; 2]);
            let connected = fill_key(entry.effect.id, &mut self.key[..n]);
            let key = connected.then_some(&self.key[..n]);
            let mut processed = true;
            match &mut entry.processor {
                Insert::Native(chain) => {
                    let automation = entry.effect.settings.automation_knob()
                        .and_then(|(parameter, _)| active(AutomationTarget::FxParameter {
                            effect: entry.effect.id, parameter,
                        }));
                    chain.set_amp_tempo(bpm);
                    chain.process_automated(frames, key, automation.map(|lane| (lane, beats)));
                }
                Insert::External(external) if !external.failed => {
                    if self.strict && external.pending.is_some() {
                        return Err(format!(
                            "{} is still loading; the export cannot omit an enabled effect",
                            external.reference.name
                        ));
                    }
                    if self.strict && external.ready.is_none() {
                        return Err(format!(
                            "{} has no ready processor; the export cannot omit an enabled effect",
                            external.reference.name
                        ));
                    }
                    if let Some(loaded) = &mut external.ready {
                        if let Err(error) =
                            loaded
                                .plugin
                                .process_automated(frames, key, bpm, sample_position, beat, playing,
                                    Some((entry.effect.id, lanes, beats)))
                        {
                            external.failed = true;
                            processed = false;
                            let message = format!(
                                "{} is bypassed after a process error: {error}",
                                external.reference.name
                            );
                            if self.strict {
                                return Err(message);
                            }
                            self.messages.push(message);
                        }
                    } else {
                        processed = false;
                    }
                }
                Insert::External(external) if self.strict => {
                    return Err(format!(
                        "{} previously failed; the export cannot omit an enabled effect",
                        external.reference.name
                    ));
                }
                Insert::External(_) => {
                    processed = false;
                }
            }
            if mix.is_some() && processed {
                for (i, frame) in frames.iter_mut().enumerate() {
                    let wet = self.mix_buf[i].clamp(0.0, 1.0);
                    let dry = 1.0 - wet;
                    frame[0] = self.dry_buf[i][0] * dry + frame[0] * wet;
                    frame[1] = self.dry_buf[i][1] * dry + frame[1] * wet;
                }
            }
        }
        Ok(())
    }

    pub fn latency_frames(&self) -> usize {
        self.entries
            .iter()
            .map(Entry::latency_frames)
            .fold(0_usize, usize::saturating_add)
    }

    /// Arrival delay of audio at an insert's input, excluding that insert's
    /// own lookahead. Sidechain alignment must use this prefix rather than the
    /// complete destination rack latency. An absent ID has no usable prefix.
    pub fn latency_before(&self, effect: Uuid) -> usize {
        if !self.entries.iter().any(|entry| entry.effect.id == effect) {
            return 0;
        }
        self.entries
            .iter()
            .take_while(|entry| entry.effect.id != effect)
            .map(Entry::latency_frames)
            .fold(0_usize, usize::saturating_add)
    }

    pub fn tail_seconds(&self) -> f64 {
        self.tail_seconds_automated(&[])
    }

    pub fn tail_seconds_automated(&self, lanes: &[AutomationLane]) -> f64 {
        self.entries
            .iter()
            .filter(|entry| entry.effect.enabled)
            .map(|entry| match &entry.processor {
                Insert::Native(chain) => chain.tail_seconds_automated(lanes),
                Insert::External(external) if !external.failed => {
                    external.ready.as_ref().map_or(0.0, |loaded| {
                        f64::from(loaded.plugin.tail_samples()) / f64::from(self.rate)
                    })
                }
                Insert::External(_) => 0.0,
            })
            .sum::<f64>()
            .min(30.0)
    }

    pub fn reset(&mut self) {
        for entry in &mut self.entries {
            match &mut entry.processor {
                Insert::Native(chain) => chain.reset(),
                Insert::External(external) => {
                    if external.failed {
                        continue;
                    }
                    if self.strict {
                        if let Some(loaded) = &mut external.ready
                            && let Err(error) = loaded.plugin.reset()
                        {
                            external.failed = true;
                            self.messages
                                .push(format!("{} reset failed: {error}", external.reference.name));
                        }
                    } else if external.pending.is_none()
                        && let Some(loaded) = external.ready.take()
                    {
                        match Pending::reset(loaded) {
                            Ok(pending) => external.pending = Some(pending),
                            Err(error) => {
                                external.failed = true;
                                self.messages.push(format!(
                                    "{} reset failed: {error}",
                                    external.reference.name
                                ));
                            }
                        }
                    }
                }
            }
        }
    }

    pub fn prepare_offline_render(&mut self) -> Result<(), String> {
        self.strict = true;
        for entry in &mut self.entries {
            if !entry.effect.enabled {
                continue;
            }
            if let Insert::External(external) = &mut entry.processor {
                if external.pending.is_some() {
                    return Err("Wait for VST3 effects to finish loading before export".into());
                }
                if external.failed {
                    return Err(format!("{} failed to load", external.reference.name));
                }
                if let Some(loaded) = &mut external.ready {
                    loaded.plugin.prepare_offline_render()?;
                } else {
                    return Err(format!(
                        "{} has no ready processor",
                        external.reference.name
                    ));
                }
            }
        }
        Ok(())
    }

    #[cfg(test)]
    pub fn effects(&self) -> impl Iterator<Item = &AudioEffect> {
        self.entries.iter().map(|entry| &entry.effect)
    }

    pub fn plugin(&self, id: Uuid) -> Option<&PluginEffect> {
        self.entries
            .iter()
            .find(|entry| entry.effect.id == id)
            .and_then(|entry| match &entry.processor {
                Insert::External(external) => external.ready.as_ref().map(|loaded| &loaded.plugin),
                _ => None,
            })
    }

    pub fn is_enabled(&self, id: Uuid) -> bool {
        self.entries.iter().any(|entry| entry.effect.id == id && entry.effect.enabled)
    }

    pub fn snapshot_pending(&self) -> bool {
        self.entries.iter().any(|entry| {
            matches!(&entry.processor, Insert::External(external) if external.pending.is_some())
        })
    }

    pub fn plugin_mut(&mut self, id: Uuid) -> Option<&mut PluginEffect> {
        self.entries
            .iter_mut()
            .find(|entry| entry.effect.id == id)
            .and_then(|entry| match &mut entry.processor {
                Insert::External(external) => {
                    external.ready.as_mut().map(|loaded| &mut loaded.plugin)
                }
                _ => None,
            })
    }

    pub fn reference(&self, id: Uuid) -> Option<&PluginRef> {
        self.entries
            .iter()
            .find(|entry| entry.effect.id == id)
            .and_then(|entry| match &entry.processor {
                Insert::External(external) => Some(&external.reference),
                _ => None,
            })
    }

    pub fn take_external(&mut self, id: Uuid, path: &Path, class_id: &str) -> Option<RackTransfer> {
        let index = self.entries.iter().position(|entry| {
            entry.effect.id == id
                && matches!(&entry.processor, Insert::External(external)
                    if external.path == path && external.reference.class_id.eq_ignore_ascii_case(class_id))
        })?;
        Some(RackTransfer(self.entries.remove(index)))
    }

    pub fn adopt_external(&mut self, transfer: RackTransfer) -> Result<(), String> {
        if self
            .entries
            .iter()
            .any(|entry| entry.effect.id == transfer.0.effect.id)
        {
            return Err("Cannot transfer an insert onto an existing effect identity".into());
        }
        self.entries.push(transfer.0);
        Ok(())
    }

    /// Snapshot acknowledgement must never restore the snapshot into the live
    /// component: that would discard editor changes made after capture.
    pub fn mark_saved_state(&mut self, id: Uuid, state: Vec<u8>) -> bool {
        let Some(entry) = self.entries.iter_mut().find(|entry| entry.effect.id == id) else {
            return false;
        };
        let Insert::External(external) = &mut entry.processor else {
            return false;
        };
        let Some(loaded) = &mut external.ready else {
            return false;
        };
        external.reference.state = state;
        external.reference.parameters.clear();
        loaded.applied = external.reference.clone();
        entry.effect.settings = EffectSettings::Vst3 {
            plugin: external.reference.clone(),
        };
        true
    }
}

impl Entry {
    fn latency_frames(&self) -> usize {
        if !self.effect.enabled {
            return 0;
        }
        match &self.processor {
            Insert::Native(chain) => chain.latency_frames(),
            Insert::External(external) if !external.failed => external
                .ready
                .as_ref()
                .map_or(0, |loaded| loaded.plugin.latency_samples() as usize),
            Insert::External(_) => 0,
        }
    }
}

fn resolve(directory: &Path, path: &str) -> PathBuf {
    let path = Path::new(path);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        directory.join(path)
    }
}

fn same_class(left: &PluginRef, right: &PluginRef) -> bool {
    left.class_id.eq_ignore_ascii_case(&right.class_id)
}

fn apply_parameter_changes(
    loaded: &mut Loaded,
    reference: &PluginRef,
    meter: [u8; 2],
) -> Result<(), String> {
    for (&id, &value) in &reference.parameters {
        if loaded.applied.parameters.get(&id) != Some(&value) {
            loaded.plugin.set_parameter(id, value)?;
        }
    }
    if loaded.meter != meter {
        loaded
            .plugin
            .set_time_signature(i32::from(meter[0]), i32::from(meter[1]))?;
        loaded.meter = meter;
    }
    loaded.applied = reference.clone();
    Ok(())
}

fn check_cancel(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Acquire) {
        Err("Effect load cancelled".into())
    } else {
        Ok(())
    }
}

fn load(
    reference: &PluginRef,
    path: &Path,
    rate: u32,
    meter: [u8; 2],
    existing: Option<Loaded>,
    cancel: &AtomicBool,
) -> Result<Loaded, String> {
    check_cancel(cancel)?;
    let (mut loaded, fresh) = match existing {
        Some(loaded) => (loaded, false),
        None => {
            let descriptor = PluginDescriptor {
                path: path.to_path_buf(),
                class_id: reference.class_id.clone(),
                name: reference.name.clone(),
                vendor: String::new(),
                category: "Fx".into(),
            };
            let plugin = PluginEffect::load(&descriptor, f64::from(rate), BLOCK)?;
            check_cancel(cancel)?;
            let base_state = plugin.save_state()?;
            (
                Loaded {
                    plugin,
                    base_state,
                    applied: reference.clone(),
                    meter,
                },
                true,
            )
        }
    };
    check_cancel(cancel)?;
    if !fresh || !reference.state.is_empty() {
        let state = if reference.state.is_empty() {
            &loaded.base_state
        } else {
            &reference.state
        };
        loaded.plugin.load_state(state)?;
    }
    loaded.plugin.refresh_automation_parameters();
    check_cancel(cancel)?;
    for (&id, &value) in &reference.parameters {
        loaded.plugin.set_parameter(id, value)?;
        check_cancel(cancel)?;
    }
    loaded
        .plugin
        .set_time_signature(i32::from(meter[0]), i32::from(meter[1]))?;
    loaded.applied = reference.clone();
    loaded.meter = meter;
    check_cancel(cancel)?;
    Ok(loaded)
}

/// Bound pending tasks as well as concurrent work. The shared native owner
/// still serializes initialization; this guard prevents unbounded helper threads.
static PENDING_LOADS: AtomicUsize = AtomicUsize::new(0);
struct LoadPermit;
impl Drop for LoadPermit {
    fn drop(&mut self) {
        PENDING_LOADS.fetch_sub(1, Ordering::AcqRel);
    }
}

fn load_slots() -> &'static (crossbeam_channel::Sender<()>, Receiver<()>) {
    static SLOTS: OnceLock<(crossbeam_channel::Sender<()>, Receiver<()>)> = OnceLock::new();
    SLOTS.get_or_init(|| {
        let (sender, receiver) = bounded(2);
        sender.send(()).expect("Initial effect load slot");
        sender.send(()).expect("Initial effect load slot");
        (sender, receiver)
    })
}
struct ActiveLoad;
impl Drop for ActiveLoad {
    fn drop(&mut self) {
        let _ = load_slots().0.try_send(());
    }
}

impl Pending {
    fn spawn(
        reference: PluginRef,
        path: PathBuf,
        rate: u32,
        meter: [u8; 2],
        existing: Option<Loaded>,
    ) -> Result<Self, String> {
        let name = format!("FX load: {}", reference.name);
        Self::spawn_job(name, PendingKind::Restore, move |cancel| {
            load(&reference, &path, rate, meter, existing, cancel)
        })
    }

    /// A live seek never waits for the native UI owner. Preserve the exact
    /// component, controller, baseline state and applied parameters while only
    /// resetting its DSP history. Until completion the insert passes dry audio.
    fn reset(mut loaded: Loaded) -> Result<Self, String> {
        let name = format!("FX reset: {}", loaded.applied.name);
        Self::spawn_job(name, PendingKind::Reset, move |cancel| {
            check_cancel(cancel)?;
            loaded.plugin.reset()?;
            check_cancel(cancel)?;
            Ok(loaded)
        })
    }

    fn spawn_job(
        name: String,
        kind: PendingKind,
        job: impl FnOnce(&AtomicBool) -> Result<Loaded, String> + Send + 'static,
    ) -> Result<Self, String> {
        PENDING_LOADS
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |count| {
                (count < 32).then_some(count + 1)
            })
            .map_err(|_| "At most 32 VST3 effect loads may be pending".to_string())?;
        let permit = LoadPermit;
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = cancel.clone();
        let (sender, result) = bounded(1);
        std::thread::Builder::new()
            .name(name)
            .spawn(move || {
                let _permit = permit;
                let active = loop {
                    if check_cancel(&worker_cancel).is_err() {
                        return;
                    }
                    match load_slots()
                        .1
                        .recv_timeout(std::time::Duration::from_millis(25))
                    {
                        Ok(()) => break ActiveLoad,
                        Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
                        Err(crossbeam_channel::RecvTimeoutError::Disconnected) => return,
                    }
                };
                let loaded = job(&worker_cancel);
                drop(active);
                if !worker_cancel.load(Ordering::Acquire) {
                    let _ = sender.send(loaded);
                }
            })
            .map_err(|error| format!("Cannot start effect loader: {error}"))?;
        Ok(Self {
            cancel,
            result,
            kind,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effects::EffectKind;
    use std::collections::BTreeMap;

    fn reference(name: &str) -> PluginRef {
        PluginRef {
            path: format!("{name}.vst3"),
            class_id: "0123456789ABCDEF0123456789ABCDEF".into(),
            name: name.into(),
            state: Vec::new(),
            parameters: BTreeMap::new(),
        }
    }

    fn pending_entry(
        effect: AudioEffect,
    ) -> (
        Entry,
        crossbeam_channel::Sender<Result<Loaded, String>>,
        Arc<AtomicBool>,
    ) {
        let EffectSettings::Vst3 { plugin } = &effect.settings else {
            panic!("VST3 fixture")
        };
        let (sender, result) = bounded(1);
        let cancel = Arc::new(AtomicBool::new(false));
        (
            Entry {
                processor: Insert::External(Box::new(External {
                    reference: plugin.clone(),
                    path: PathBuf::from(&plugin.path),
                    meter: [4, 4],
                    ready: None,
                    pending: Some(Pending {
                        cancel: cancel.clone(),
                        result,
                        kind: PendingKind::Restore,
                    }),
                    failed: false,
                })),
                effect,
            },
            sender,
            cancel,
        )
    }

    fn process_constant(rack: &mut AudioRack, count: usize) -> [[f32; 2]; BLOCK] {
        let mut frames = [[0.0; 2]; BLOCK];
        for index in 0..count {
            frames.fill([0.2; 2]);
            rack.process(
                &mut frames,
                |_, _| false,
                120.0,
                (index * BLOCK) as i64,
                0.0,
                true,
            )
            .unwrap();
        }
        frames
    }

    #[test]
    fn ordered_native_gain_and_limiter_change_sound_when_reordered() {
        let mut gain = AudioEffect::new(EffectKind::Gain);
        gain.settings = EffectSettings::Gain { gain_db: 18.0 };
        let mut limiter = AudioEffect::new(EffectKind::Limiter);
        limiter.settings = EffectSettings::Limiter {
            ceiling_db: -6.0,
            release_ms: 100.0,
            true_peak: false,
        };
        let mut rack = AudioRack::new(48_000);
        rack.update(
            &[gain.clone(), limiter.clone()],
            Path::new(""),
            false,
            [4, 4],
        )
        .unwrap();
        let limited = process_constant(&mut rack, 20);
        rack.update(&[limiter, gain], Path::new(""), false, [4, 4])
            .unwrap();
        rack.reset();
        let gained = process_constant(&mut rack, 20);
        assert!(limited.iter().flatten().all(|sample| sample.abs() <= 0.502));
        assert!(gained.last().unwrap()[0] > 1.5);
    }

    #[test]
    fn delay_history_survives_id_preserving_reorder_and_bypass() {
        let mut delay = AudioEffect::new(EffectKind::Delay);
        delay.settings = EffectSettings::Delay {
            time_ms: 10.0,
            feedback: 0.5,
            mix: 1.0,
            repeats_low_pass_hz: None,
        };
        let gain = AudioEffect::new(EffectKind::Gain);
        let mut rack = AudioRack::new(48_000);
        rack.update(&[delay.clone(), gain.clone()], Path::new(""), false, [4, 4])
            .unwrap();
        // Allow initial mix smoothing to settle, then feed one impulse.
        for index in 0..4 {
            let mut frames = [[0.0; 2]; BLOCK];
            rack.process(
                &mut frames,
                |_, _| false,
                120.0,
                (index * BLOCK) as i64,
                0.0,
                true,
            )
            .unwrap();
        }
        let mut frames = [[0.0; 2]; BLOCK];
        frames[0] = [1.0; 2];
        rack.process(&mut frames, |_, _| false, 120.0, 512, 0.0, true)
            .unwrap();
        rack.update(&[gain, delay], Path::new(""), false, [4, 4])
            .unwrap();
        let mut echo_peak = 0.0_f32;
        for index in 0..5 {
            frames.fill([0.0; 2]);
            rack.process(
                &mut frames,
                |_, _| false,
                120.0,
                640 + (index * BLOCK) as i64,
                0.0,
                true,
            )
            .unwrap();
            echo_peak = frames
                .iter()
                .flatten()
                .fold(echo_peak, |peak, sample| peak.max(sample.abs()));
        }
        assert!(echo_peak > 0.5, "Reordering discarded the delayed impulse");
    }

    #[test]
    fn pending_effect_does_not_interrupt_backing_or_restart_on_mix_updates() {
        let effect = AudioEffect::vst3(reference("Pending"));
        let (entry, _sender, cancel) = pending_entry(effect.clone());
        let mut rack = AudioRack::new(48_000);
        rack.entries.push(entry);
        rack.update(std::slice::from_ref(&effect), Path::new(""), true, [4, 4])
            .unwrap();
        assert!(!cancel.load(Ordering::Acquire));
        let frames = process_constant(&mut rack, 1);
        assert_eq!(frames, [[0.2; 2]; BLOCK]);
        let Insert::External(external) = &rack.entries[0].processor else {
            panic!("External")
        };
        assert!(Arc::ptr_eq(
            &external.pending.as_ref().unwrap().cancel,
            &cancel
        ));
        assert!(rack.poll().is_empty());
    }

    #[test]
    fn stale_removed_load_is_cancelled_and_cannot_publish_a_failure() {
        let effect = AudioEffect::vst3(reference("Removed"));
        let (entry, sender, cancel) = pending_entry(effect);
        let mut rack = AudioRack::new(48_000);
        rack.entries.push(entry);
        rack.update(&[], Path::new(""), true, [4, 4]).unwrap();
        assert!(cancel.load(Ordering::Acquire));
        assert!(sender.send(Err("Stale result".into())).is_err());
        assert!(rack.poll().is_empty());
    }

    #[test]
    fn cross_rack_transfer_preserves_pending_owner_and_refuses_path_class_mismatch() {
        let effect = AudioEffect::vst3(reference("Moved owner"));
        let (entry, sender, cancel) = pending_entry(effect.clone());
        let mut source = AudioRack::new(48_000);
        source.entries.push(entry);
        assert!(
            source
                .take_external(
                    effect.id,
                    Path::new("other.vst3"),
                    "0123456789ABCDEF0123456789ABCDEF"
                )
                .is_none()
        );
        assert!(
            source
                .take_external(effect.id, Path::new("Moved owner.vst3"), "wrong class")
                .is_none()
        );
        assert!(!cancel.load(Ordering::Acquire));
        let transferred = source
            .take_external(
                effect.id,
                Path::new("Moved owner.vst3"),
                "0123456789abcdef0123456789abcdef",
            )
            .unwrap();
        assert!(source.entries.is_empty());
        let mut destination = AudioRack::new(48_000);
        destination.adopt_external(transferred).unwrap();
        destination
            .update(&[effect], Path::new(""), true, [4, 4])
            .unwrap();
        assert!(!cancel.load(Ordering::Acquire));
        let Insert::External(external) = &destination.entries[0].processor else {
            unreachable!()
        };
        assert!(Arc::ptr_eq(
            &external.pending.as_ref().unwrap().cancel,
            &cancel
        ));
        assert_eq!(process_constant(&mut destination, 1), [[0.2; 2]; BLOCK]);
        sender
            .send(Err("Moved result belongs to destination".into()))
            .unwrap();
        assert!(source.poll().is_empty());
        assert_eq!(destination.poll().len(), 1);
    }

    #[test]
    fn changed_state_cancels_an_obsolete_pending_result_even_when_bypassed() {
        let mut effect = AudioEffect::vst3(reference("Changed"));
        let (entry, sender, cancel) = pending_entry(effect.clone());
        let mut rack = AudioRack::new(48_000);
        rack.entries.push(entry);
        effect.enabled = false;
        let EffectSettings::Vst3 { plugin } = &mut effect.settings else {
            unreachable!()
        };
        plugin.state = vec![1, 2, 3];
        rack.update(&[effect], Path::new(""), true, [4, 4]).unwrap();
        assert!(cancel.load(Ordering::Acquire));
        assert!(sender.send(Err("Old state result".into())).is_err());
        assert!(rack.poll().is_empty());
        assert_eq!(process_constant(&mut rack, 1), [[0.2; 2]; BLOCK]);
    }

    #[test]
    fn asynchronous_reset_does_not_wait_or_restart_for_parameter_and_meter_changes() {
        let mut effect = AudioEffect::vst3(reference("Reset queue"));
        let (mut entry, _unused_sender, _) = pending_entry(effect.clone());
        let (started, running) = bounded(1);
        let (release, released) = bounded(1);
        let pending = Pending::spawn_job("FX fake reset".into(), PendingKind::Reset, move |_| {
            started.send(std::thread::current().id()).unwrap();
            released
                .recv_timeout(std::time::Duration::from_secs(5))
                .unwrap();
            Err("Controlled reset failure".into())
        })
        .unwrap();
        let cancel = pending.cancel.clone();
        let Insert::External(external) = &mut entry.processor else {
            unreachable!()
        };
        external.pending = Some(pending);
        let mut rack = AudioRack::new(48_000);
        rack.entries.push(entry);
        assert_ne!(
            running
                .recv_timeout(std::time::Duration::from_secs(2))
                .unwrap(),
            std::thread::current().id(),
        );
        let EffectSettings::Vst3 { plugin } = &mut effect.settings else {
            unreachable!()
        };
        plugin.parameters.insert(42, 0.75);
        rack.update(&[effect], Path::new(""), true, [7, 8]).unwrap();
        rack.reset(); // A second seek coalesces with the pending reset.
        assert!(!cancel.load(Ordering::Acquire));
        let Insert::External(external) = &rack.entries[0].processor else {
            unreachable!()
        };
        assert!(Arc::ptr_eq(
            &external.pending.as_ref().unwrap().cancel,
            &cancel,
        ));
        assert_eq!(process_constant(&mut rack, 1), [[0.2; 2]; BLOCK]);
        assert!(rack.poll().is_empty());
        release.send(()).unwrap();
        let timeout = std::time::Instant::now() + std::time::Duration::from_secs(2);
        let mut messages = Vec::new();
        while std::time::Instant::now() < timeout && messages.is_empty() {
            messages.extend(rack.poll());
            std::thread::yield_now();
        }
        assert_eq!(messages.len(), 1);
        assert!(messages[0].contains("Controlled reset failure"));
        assert!(rack.poll().is_empty());
    }

    #[test]
    fn offline_cannot_succeed_with_pending_failed_or_missing_enabled_inserts() {
        let effect = AudioEffect::vst3(reference("Offline failure"));
        let (entry, sender, _) = pending_entry(effect);
        let mut rack = AudioRack::new(48_000);
        rack.entries.push(entry);
        assert!(rack.prepare_offline_render().is_err());
        let mut frames = [[0.2; 2]; BLOCK];
        let result = rack.process(&mut frames, |_, _| false, 120.0, 0, 0.0, true);
        assert!(result.unwrap_err().contains("still loading"));
        assert_eq!(frames, [[0.2; 2]; BLOCK]);
        sender.send(Err("Vendor failed".into())).unwrap();
        assert_eq!(rack.poll().len(), 1);
        assert!(rack.prepare_offline_render().is_err());
        let result = rack.process(&mut frames, |_, _| false, 120.0, 0, 0.0, true);
        assert!(result.unwrap_err().contains("previously failed"));
        let Insert::External(external) = &mut rack.entries[0].processor else {
            unreachable!()
        };
        external.failed = false;
        assert!(rack.prepare_offline_render().is_err());
        let result = rack.process(&mut frames, |_, _| false, 120.0, 0, 0.0, true);
        assert!(result.unwrap_err().contains("no ready processor"));
        // A deliberately bypassed insert is a valid offline choice.
        rack.entries[0].effect.enabled = false;
        rack.prepare_offline_render().unwrap();
        assert_eq!(process_constant(&mut rack, 1), [[0.2; 2]; BLOCK]);
    }

    #[test]
    fn detector_latency_uses_only_enabled_prefix_and_follows_reorder() {
        let first = AudioEffect::new(EffectKind::GuitarDenoise);
        let second = AudioEffect::new(EffectKind::GuitarDenoise);
        let detector = AudioEffect::new(EffectKind::Compressor);
        let after = AudioEffect::new(EffectKind::GuitarDenoise);
        let mut rack = AudioRack::new(48_000);
        rack.update(
            &[
                first.clone(),
                second.clone(),
                detector.clone(),
                after.clone(),
            ],
            Path::new(""),
            false,
            [4, 4],
        )
        .unwrap();
        let latency = rack.latency_before(second.id);
        assert!(latency > 0, "Fixture must exercise a nonzero DSP delay");
        assert_eq!(rack.latency_before(first.id), 0);
        assert_eq!(rack.latency_before(detector.id), latency * 2);
        assert_eq!(rack.latency_frames(), latency * 3);
        assert_eq!(rack.latency_before(Uuid::new_v4()), 0);
        let mut bypassed = second;
        bypassed.enabled = false;
        rack.update(
            &[after, detector.clone(), bypassed, first],
            Path::new(""),
            false,
            [4, 4],
        )
        .unwrap();
        assert_eq!(rack.latency_before(detector.id), latency);
        assert_eq!(rack.latency_frames(), latency * 2);
    }

    #[test]
    fn failed_effect_is_reported_once_and_unchanged_updates_do_not_retry() {
        let effect = AudioEffect::vst3(reference("Failed"));
        let (entry, sender, _) = pending_entry(effect.clone());
        let mut rack = AudioRack::new(48_000);
        rack.entries.push(entry);
        sender
            .send(Err("Fixture initialization error".into()))
            .unwrap();
        assert_eq!(rack.poll().len(), 1);
        assert!(rack.poll().is_empty());
        rack.update(&[effect], Path::new(""), true, [4, 4]).unwrap();
        let Insert::External(external) = &rack.entries[0].processor else {
            panic!("External")
        };
        assert!(external.failed && external.pending.is_none() && external.ready.is_none());
        assert_eq!(process_constant(&mut rack, 1), [[0.2; 2]; BLOCK]);
    }

    #[test]
    fn connected_silent_sidechain_does_not_use_the_main_compressor_input() {
        let mut compressor = AudioEffect::new(EffectKind::Compressor);
        compressor.settings = EffectSettings::Compressor {
            threshold_db: -40.0,
            ratio: 10.0,
            attack_ms: 0.1,
            release_ms: 30.0,
            knee_db: 0.0,
            makeup_db: 0.0,
        };
        let mut internal = AudioRack::new(48_000);
        internal
            .update(
                std::slice::from_ref(&compressor),
                Path::new(""),
                false,
                [4, 4],
            )
            .unwrap();
        let internally_compressed = process_constant(&mut internal, 30);
        let mut external = AudioRack::new(48_000);
        external
            .update(&[compressor], Path::new(""), false, [4, 4])
            .unwrap();
        let mut frames = [[0.2; 2]; BLOCK];
        for index in 0..30 {
            frames.fill([0.2; 2]);
            external
                .process(
                    &mut frames,
                    |_, key| {
                        key.fill([0.0; 2]);
                        true
                    },
                    120.0,
                    (index * BLOCK) as i64,
                    0.0,
                    true,
                )
                .unwrap();
        }
        assert!((frames.last().unwrap()[0] - 0.2).abs() < 1e-6);
        assert!(internally_compressed.last().unwrap()[0] < 0.05);
    }

    #[test]
    #[ignore = "Requires NOCTAVE_TEST_VST3_FX; no editor, device, or user project is opened"]
    fn installed_mixed_rack_preserves_identity_editor_edits_and_acknowledged_state() {
        let path = std::env::var("NOCTAVE_TEST_VST3_FX").expect("Set NOCTAVE_TEST_VST3_FX");
        let descriptor = crate::plugins::probe_descriptors(Path::new(&path))
            .unwrap()
            .into_iter()
            .find(PluginDescriptor::is_effect)
            .expect("Audio effect class");
        let reference = PluginRef {
            path,
            class_id: descriptor.class_id,
            name: descriptor.name,
            state: Vec::new(),
            parameters: BTreeMap::new(),
        };
        let gain = AudioEffect::new(EffectKind::Gain);
        let external = AudioEffect::vst3(reference);
        let delay = AudioEffect::new(EffectKind::Delay);
        let mut rack = AudioRack::new(48_000);
        rack.update(
            &[gain.clone(), external.clone(), delay.clone()],
            Path::new(""),
            false,
            [4, 4],
        )
        .unwrap();
        let native = rack.plugin_mut(external.id).unwrap();
        let instance = native.instance_id();
        let initial_parameters = native.parameters().unwrap();
        let parameter = initial_parameters
            .iter()
            .find(|parameter| !parameter.read_only && parameter.step_count == 0)
            .expect("Fixture must expose an editable continuous parameter");
        let initial_state = native.save_state().unwrap();
        let edited = if parameter.value > 0.5 { 0.2 } else { 0.8 };
        native.set_parameter(parameter.id, edited).unwrap();
        native.flush_pending_parameters().unwrap();
        // Capture acknowledgement can race with a later editor change. It is
        // metadata only and must never feed the older captured state back in.
        assert!(rack.mark_saved_state(external.id, initial_state));
        let acknowledged = rack
            .effects()
            .find(|effect| effect.id == external.id)
            .unwrap()
            .clone();
        rack.update(
            &[delay, acknowledged.clone(), gain],
            Path::new(""),
            false,
            [4, 4],
        )
        .unwrap();
        let native = rack.plugin_mut(external.id).unwrap();
        assert_eq!(
            native.instance_id(),
            instance,
            "Reorder reloaded the component"
        );
        assert!(
            native
                .parameters()
                .unwrap()
                .iter()
                .any(|item| { item.id == parameter.id && (item.value - edited).abs() < 0.01 })
        );
        let mut changed = acknowledged;
        let EffectSettings::Vst3 { plugin } = &mut changed.settings else {
            unreachable!()
        };
        plugin.parameters.insert(parameter.id, parameter.value);
        rack.update(&[changed.clone()], Path::new(""), false, [7, 8])
            .unwrap();
        let native = rack.plugin_mut(external.id).unwrap();
        native.flush_pending_parameters().unwrap();
        assert_eq!(native.instance_id(), instance);
        assert!(native.parameters().unwrap().iter().any(|item| {
            item.id == parameter.id && (item.value - parameter.value).abs() < 0.01
        }));
        // Removing a saved parameter override restores the acknowledged state
        // on the same component rather than leaving the override stuck.
        let EffectSettings::Vst3 { plugin } = &mut changed.settings else {
            unreachable!()
        };
        plugin.parameters.clear();
        rack.update(&[changed], Path::new(""), false, [7, 8])
            .unwrap();
        assert_eq!(rack.plugin(external.id).unwrap().instance_id(), instance);
        // Live seek resets history through the bounded helper, preserving the
        // same native component while its owner may be busy with another job.
        rack.strict = false;
        let started = std::time::Instant::now();
        rack.reset();
        assert!(started.elapsed() < std::time::Duration::from_millis(100));
        assert!(rack.plugin(external.id).is_none());
        assert_eq!(process_constant(&mut rack, 1), [[0.2; 2]; BLOCK]);
        let timeout = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while rack.plugin(external.id).is_none() && std::time::Instant::now() < timeout {
            let messages = rack.poll();
            assert!(messages.is_empty(), "Reset failed: {messages:?}");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert_eq!(rack.plugin(external.id).unwrap().instance_id(), instance);
        rack.prepare_offline_render().unwrap();
        let rendered = process_constant(&mut rack, 4);
        assert!(rendered.iter().flatten().all(|sample| sample.is_finite()));
        let relocated_settings = rack.effects().next().unwrap().clone();
        let native = rack.plugin_mut(external.id).unwrap();
        native.set_parameter(parameter.id, edited).unwrap();
        native.flush_pending_parameters().unwrap();
        let EffectSettings::Vst3 { plugin: reference } = &relocated_settings.settings else {
            unreachable!()
        };
        let owner = rack
            .take_external(external.id, Path::new(&reference.path), &reference.class_id)
            .unwrap();
        let mut target_rack = AudioRack::new(48_000);
        target_rack.adopt_external(owner).unwrap();
        target_rack
            .update(&[relocated_settings], Path::new(""), false, [7, 8])
            .unwrap();
        let native = target_rack.plugin(external.id).unwrap();
        assert_eq!(
            native.instance_id(),
            instance,
            "Cross-rack move replaced the native owner"
        );
        assert!(
            native
                .parameters()
                .unwrap()
                .iter()
                .any(|item| item.id == parameter.id && (item.value - edited).abs() < 0.01),
            "Cross-rack move discarded an unsaved editor edit"
        );
        println!(
            "Mixed native/VST3 rack: component preserved across reorder, cross-rack move, unsaved editor edits, state acknowledgement, parameter edits, meter change, state restore, offline mode; parameter {}",
            parameter.id
        );
    }
}
