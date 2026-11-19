//! All VST controllers share one native UI owner thread. Native
//! paint/timer callbacks must never run on the render worker's audio deadline.
use super::{MT_OUTPUT_CLASS_ID, PluginDescriptor, PluginParameter};
use crossbeam_channel::{Receiver, Sender, bounded, unbounded};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::thread;
use std::time::{Duration, Instant};
use vst3_host::{BusAudioBuffers, Plugin, PluginWindow, Vst3Host};

type SharedPlugin = Arc<Mutex<Plugin>>;
type ControlJob = Box<dyn FnOnce(&SharedPlugin, &mut Option<PluginWindow>) + Send>;
pub(super) type Response<T> = Receiver<Result<T, String>>;

type InstanceId = uuid::Uuid;
type OwnerJob<T> = Box<dyn FnOnce(&mut BTreeMap<InstanceId, T>) + Send>;

/// Entries are created, serviced, and destroyed only on the shared UI thread.
/// A second instance must not create a second JUCE/global message-loop owner.
struct OwnerEntry {
    plugin: SharedPlugin,
    editor: Option<PluginWindow>,
    block_size: usize,
    errors: Sender<String>,
    refresh: Sender<BusAudioBuffers>,
    status: Arc<ControlStatus>,
    role: ControlRole,
}

#[derive(Clone, Copy)]
pub(super) enum ControlRole {
    Instrument,
    Effect,
}

impl OwnerEntry {
    fn service(&mut self) {
        self.status.editor_open.store(
            self.editor.as_ref().is_some_and(PluginWindow::is_open),
            Ordering::Release,
        );
        if let Some(window) = &self.editor {
            if let Err(error) = window.service_platform_events() {
                let _ = self.errors.send(error.to_string());
            }
            if window.closed_by_user() {
                close(&mut self.editor);
                self.status.editor_open.store(false, Ordering::Release);
            }
        }
        // Rendering wins routine UI contention. Lifecycle commands explicitly serialize.
        let mut plugin = match self.plugin.try_lock() {
            Ok(plugin) => plugin,
            Err(std::sync::TryLockError::Poisoned(poison)) => poison.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => return,
        };
        plugin.service_run_loop();
        match plugin.service_host_requests() {
            Ok(flags) if flags.io_changed() || flags.reload_component() => {
                match configure_role_buses(&mut plugin, self.role).and_then(|()| {
                    plugin
                        .create_bus_audio_buffers(self.block_size)
                        .map_err(|e| e.to_string())
                }) {
                    Ok(buffers) => {
                        let _ = self.refresh.try_send(buffers);
                    }
                    Err(error) => {
                        let _ = self.errors.send(error);
                    }
                }
            }
            Ok(_) => {}
            Err(error) => {
                let _ = self.errors.send(error.to_string());
            }
        }
        self.status
            .latency_samples
            .store(plugin.latency_samples(), Ordering::Relaxed);
        self.status
            .tail_samples
            .store(plugin.tail_samples(), Ordering::Relaxed);
    }
}

impl Drop for OwnerEntry {
    fn drop(&mut self) {
        close(&mut self.editor);
        self.status.editor_open.store(false, Ordering::Release);
        let _ = lock(&self.plugin).stop_processing();
        // PluginInstrument relinquishes the DSP Arc before enqueuing removal,
        // so native component/module destruction stays on this UI owner.
    }
}

/// One mailbox, one owner, regardless of the number of instrument instances.
/// The generic registry lets tests exercise real dispatch/teardown using fake
/// native resources without requiring an installed or licensed plugin.
fn run_owner<T>(
    incoming: Receiver<OwnerJob<T>>,
    mut service: impl FnMut(&mut BTreeMap<InstanceId, T>),
) {
    let mut entries = BTreeMap::new();
    let mut next_frame = Instant::now();
    loop {
        let wait = next_frame.saturating_duration_since(Instant::now());
        match incoming.recv_timeout(wait) {
            Ok(job) => job(&mut entries),
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
        }
        if Instant::now() >= next_frame {
            next_frame = Instant::now() + Duration::from_millis(16);
            service(&mut entries);
        }
    }
}

fn publish_owned<T, R>(
    entries: &mut BTreeMap<InstanceId, T>,
    instance_id: InstanceId,
    entry: T,
    result: R,
    ready: Sender<Result<R, String>>,
) {
    // Publish only after the owner retains the native resource. On a lost
    // caller, both the reply and the registry entry are released on this owner.
    entries.insert(instance_id, entry);
    if ready.send(Ok(result)).is_err() {
        entries.remove(&instance_id);
    }
}

fn abandon_owned<T: 'static, R>(
    commands: &Sender<OwnerJob<T>>,
    instance_id: InstanceId,
    loaded: Receiver<R>,
) {
    // A racing reply may hold a native Arc: drop it while the owner reference
    // still exists, before asking that owner to perform final teardown.
    drop(loaded);
    let _ = commands.send(Box::new(move |entries| {
        entries.remove(&instance_id);
    }));
}

pub(super) fn probe_on_owner(path: std::path::PathBuf) -> Result<Vec<PluginDescriptor>, String> {
    // Introspection instantiates a real component. Serialize it with pending
    // teardown on the same initialized COM apartment as live instances.
    let (reply, result) = bounded(1);
    owner_commands()?.send(Box::new(move |_| {
        let _ = reply.send(super::read_native_descriptors(&path));
    })).map_err(|_| "VST controller thread has stopped".to_string())?;
    result.recv_timeout(Duration::from_secs(30))
        .map_err(|_| "VST descriptor probe timed out".to_string())?
}

fn owner_commands() -> Result<Sender<OwnerJob<OwnerEntry>>, String> {
    // VST3 defines one UI-thread domain for initialization and controllers:
    // https://steinbergmedia.github.io/vst3_dev_portal/pages/Technical%2BDocumentation/API%2BDocumentation/Index.html
    // Keep the UI thread for the process lifetime. Replacing it after removing
    // the last instance would invalidate a DLL's global message-thread identity.
    static OWNER: OnceLock<Result<Sender<OwnerJob<OwnerEntry>>, String>> = OnceLock::new();
    OWNER
        .get_or_init(|| {
            let (commands, incoming) = unbounded();
            thread::Builder::new()
                .name("VST UI".into())
                .spawn(move || {
                    #[cfg(windows)]
                    let _apartment = NativeApartment::new();
                    run_owner(
                        incoming,
                        |entries: &mut BTreeMap<InstanceId, OwnerEntry>| {
                            // Dispatch once per owner frame, including when all editors are closed.
                            // Vendor paint callbacks run without any host DSP mutex held.
                            PluginWindow::pump_thread_events();
                            for entry in entries.values_mut() {
                                entry.service();
                            }
                        },
                    );
                })
                .map_err(|error| format!("Cannot start VST controller thread: {error}"))?;
            Ok(commands)
        })
        .clone()
}

fn lock(plugin: &SharedPlugin) -> MutexGuard<'_, Plugin> {
    plugin.lock().unwrap_or_else(|poison| poison.into_inner())
}

pub(super) struct ControlOwner {
    commands: Sender<OwnerJob<OwnerEntry>>,
    instance_id: InstanceId,
    removed: bool,
    errors: Receiver<String>,
    error_sender: Sender<String>,
    refresh: Receiver<BusAudioBuffers>,
    status: Arc<ControlStatus>,
}

#[derive(Default)]
struct ControlStatus {
    editor_open: AtomicBool,
    has_editor: AtomicBool,
    latency_samples: AtomicU32,
    tail_samples: AtomicU32,
}

// Native editor frameworks may use OLE/DirectWrite even when their VST COM
// objects are private interfaces. Initialize the owning UI thread explicitly.
#[cfg(windows)]
struct NativeApartment(bool);
#[cfg(windows)]
impl NativeApartment {
    fn new() -> Self {
        #[link(name = "ole32")]
        unsafe extern "system" {
            fn OleInitialize(reserved: *mut std::ffi::c_void) -> i32;
        }
        Self(unsafe { OleInitialize(std::ptr::null_mut()) } >= 0)
    }
}
#[cfg(windows)]
impl Drop for NativeApartment {
    fn drop(&mut self) {
        #[link(name = "ole32")]
        unsafe extern "system" {
            fn OleUninitialize();
        }
        if self.0 {
            unsafe {
                OleUninitialize();
            }
        }
    }
}

impl ControlOwner {
    pub(super) fn spawn(
        descriptor: &PluginDescriptor,
        sample_rate: f64,
        block_size: usize,
    ) -> Result<(Self, SharedPlugin, BusAudioBuffers, PluginDescriptor), String> {
        Self::spawn_for_role(descriptor, sample_rate, block_size, ControlRole::Instrument)
    }

    pub(super) fn spawn_for_role(
        descriptor: &PluginDescriptor,
        sample_rate: f64,
        block_size: usize,
        role: ControlRole,
    ) -> Result<(Self, SharedPlugin, BusAudioBuffers, PluginDescriptor), String> {
        let descriptor = descriptor.clone();
        let commands = owner_commands()?;
        let instance_id = uuid::Uuid::new_v4();
        let (ready, loaded) = bounded(1);
        let (errors_tx, errors) = unbounded();
        let error_sender = errors_tx.clone();
        let (refresh_tx, refresh) = bounded(1);
        let status = Arc::new(ControlStatus::default());
        let owner_status = status.clone();
        commands
            .send(Box::new(move |entries| {
                let (plugin, buffers, descriptor) =
                    match load(&descriptor, sample_rate, block_size, role) {
                        Ok(result) => result,
                        Err(error) => {
                            let _ = ready.send(Err(error));
                            return;
                        }
                    };
                let plugin = Arc::new(Mutex::new(plugin));
                {
                    let native = lock(&plugin);
                    owner_status
                        .has_editor
                        .store(native.has_editor(), Ordering::Relaxed);
                    owner_status
                        .latency_samples
                        .store(native.latency_samples(), Ordering::Relaxed);
                    owner_status
                        .tail_samples
                        .store(native.tail_samples(), Ordering::Relaxed);
                }
                // Retain the owner reference before publishing the DSP Arc. A caller
                // timing out may drop an unconsumed reply on its own thread.
                publish_owned(
                    entries,
                    instance_id,
                    OwnerEntry {
                        plugin: plugin.clone(),
                        editor: None,
                        block_size,
                        errors: errors_tx,
                        refresh: refresh_tx,
                        status: owner_status,
                        role,
                    },
                    (plugin, buffers, descriptor),
                    ready,
                );
            }))
            .map_err(|_| "VST controller thread has stopped".to_string())?;
        let (plugin, buffers, descriptor) = match loaded.recv_timeout(Duration::from_secs(30)) {
            Ok(result) => result?,
            Err(_) => {
                // Drop the reply channel before removal: a racing load reply must
                // release its DSP Arc while the registry still retains its owner Arc.
                abandon_owned(&commands, instance_id, loaded);
                return Err("VST initialization did not finish within 30 seconds".into());
            }
        };
        Ok((
            Self {
                commands,
                instance_id,
                removed: false,
                errors,
                error_sender,
                refresh,
                status,
            },
            plugin,
            buffers,
            descriptor,
        ))
    }

    fn enqueue(&self, job: ControlJob) -> Result<(), String> {
        let instance_id = self.instance_id;
        self.commands
            .send(Box::new(move |entries| {
                if let Some(entry) = entries.get_mut(&instance_id) {
                    job(&entry.plugin, &mut entry.editor);
                }
            }))
            .map_err(|_| "VST controller thread has stopped".to_string())
    }

    fn request<R: Send + 'static>(
        &self,
        job: impl FnOnce(&SharedPlugin, &mut Option<PluginWindow>) -> Result<R, String> + Send + 'static,
    ) -> Result<Response<R>, String> {
        let (answer, result) = bounded(1);
        self.enqueue(Box::new(move |plugin, editor| {
            let _ = answer.send(job(plugin, editor));
        }))?;
        Ok(result)
    }

    fn call<R: Send + 'static>(
        &self,
        job: impl FnOnce(&SharedPlugin, &mut Option<PluginWindow>) -> Result<R, String> + Send + 'static,
    ) -> Result<R, String> {
        self.request(job)?
            .recv_timeout(Duration::from_secs(10))
            .map_err(|_| "VST controller operation did not finish within 10 seconds".to_string())?
    }

    pub(super) fn open_editor(&self, hidden: bool) -> Result<(), String> {
        let status = self.status.clone();
        self.call(move |plugin, editor| {
            open(plugin, editor, hidden)?;
            status.editor_open.store(true, Ordering::Release);
            Ok(())
        })
    }

    pub(super) fn request_editor(&self, should_open: bool) -> Result<(), String> {
        let status = self.status.clone();
        let errors = self.error_sender.clone();
        self.enqueue(Box::new(move |plugin, editor| {
            if should_open {
                if let Err(error) = open(plugin, editor, false) {
                    let _ = errors.send(error);
                }
            } else {
                close(editor);
            }
            status.editor_open.store(
                editor.as_ref().is_some_and(PluginWindow::is_open),
                Ordering::Release,
            );
        }))
    }

    pub(super) fn close_editor(&self) -> Result<(), String> {
        let status = self.status.clone();
        self.call(move |_, editor| {
            close(editor);
            status.editor_open.store(false, Ordering::Release);
            Ok(())
        })
    }

    pub(super) fn editor_is_open(&self) -> bool {
        self.status.editor_open.load(Ordering::Acquire)
    }

    pub(super) fn parameters(&self) -> Result<Vec<PluginParameter>, String> {
        self.request_parameters()?
            .recv_timeout(Duration::from_secs(10))
            .map_err(|_| "VST parameter query did not finish within 10 seconds".to_string())?
    }

    pub(super) fn request_parameters(&self) -> Result<Response<Vec<PluginParameter>>, String> {
        self.request(|plugin, _| {
            let parameters = {
                let native = lock(plugin);
                native.get_parameters().map_err(|e| e.to_string())?
            };
            Ok(parameters
                .into_iter()
                .map(|parameter| {
                    // Formatting thousands of controller values must not keep
                    // the DSP mutex for the entire query. Each native call
                    // retains its owner-thread serialization while audio can
                    // render between individual values.
                    let display = lock(plugin)
                        .format_parameter(parameter.id, parameter.value)
                        .unwrap_or_else(|_| format!("{:.3}", parameter.value));
                    PluginParameter {
                        id: parameter.id,
                        name: parameter.name,
                        unit: parameter.unit,
                        value: parameter.value,
                        min: parameter.min,
                        max: parameter.max,
                        default: parameter.default,
                        step_count: parameter.step_count,
                        read_only: parameter.is_read_only,
                        can_automate: parameter.can_automate,
                        display,
                    }
                })
                .collect())
        })
    }

    pub(super) fn has_editor(&self) -> bool {
        self.status.has_editor.load(Ordering::Relaxed)
    }

    pub(super) fn latency_samples(&self) -> u32 {
        self.status.latency_samples.load(Ordering::Relaxed)
    }

    pub(super) fn tail_samples(&self) -> u32 {
        self.status.tail_samples.load(Ordering::Relaxed)
    }

    pub(super) fn save_state(&self) -> Result<Vec<u8>, String> {
        self.request_state()?
            .recv_timeout(Duration::from_secs(10))
            .map_err(|_| "VST state query did not finish within 10 seconds".to_string())?
    }

    pub(super) fn request_state(&self) -> Result<Response<Vec<u8>>, String> {
        self.request(|plugin, _| lock(plugin).save_state().map_err(|e| e.to_string()))
    }

    pub(super) fn load_state(
        &self,
        state: &[u8],
        block_size: usize,
    ) -> Result<BusAudioBuffers, String> {
        self.load_state_for_role(state, block_size, ControlRole::Instrument)
    }

    pub(super) fn load_state_for_role(
        &self,
        state: &[u8],
        block_size: usize,
        role: ControlRole,
    ) -> Result<BusAudioBuffers, String> {
        let state = state.to_vec();
        let status = self.status.clone();
        let refresh = self.refresh.clone();
        self.call(move |plugin, _| {
            let mut plugin = lock(plugin);
            // An older I/O notification must not overwrite the synchronous
            // post-restore layout when service_editor next polls this mailbox.
            for _ in refresh.try_iter() {}
            plugin.load_state(&state).map_err(|e| e.to_string())?;
            configure_role_buses(&mut plugin, role)?;
            // Offline rendering can begin before the next UI tick. Publish a
            // preset's latency/tail now, before returning its rebuilt buses.
            status
                .latency_samples
                .store(plugin.latency_samples(), Ordering::Relaxed);
            status
                .tail_samples
                .store(plugin.tail_samples(), Ordering::Relaxed);
            plugin
                .create_bus_audio_buffers(block_size)
                .map_err(|e| e.to_string())
        })
    }

    pub(super) fn prepare_offline_render(
        &self,
        block_size: usize,
    ) -> Result<BusAudioBuffers, String> {
        let status = self.status.clone();
        let refresh = self.refresh.clone();
        self.call(move |plugin, _| {
            let mut plugin = lock(plugin);
            // A preceding native I/O request may have queued buffers from the
            // old configuration. The synchronous result below supersedes them.
            for _ in refresh.try_iter() {}
            plugin.stop_processing().map_err(|e| e.to_string())?;
            let configured = plugin
                .set_process_mode(vst3_host::ProcessMode::Offline)
                .map_err(|e| e.to_string());
            // Resume even when the vendor declines Offline; the SDK host rolls
            // back failed setupProcessing calls to its previous process mode.
            let resumed = plugin.start_processing().map_err(|e| e.to_string());
            status
                .latency_samples
                .store(plugin.latency_samples(), Ordering::Relaxed);
            status
                .tail_samples
                .store(plugin.tail_samples(), Ordering::Relaxed);
            match (configured, resumed) {
                (Err(error), Err(resume)) => {
                    return Err(format!(
                        "{error}; resuming the instrument also failed: {resume}"
                    ));
                }
                (Err(error), Ok(())) | (Ok(()), Err(error)) => return Err(error),
                (Ok(()), Ok(())) => {}
            }
            plugin
                .create_bus_audio_buffers(block_size)
                .map_err(|e| e.to_string())
        })
    }

    pub(super) fn poll(&self) -> Result<Option<BusAudioBuffers>, String> {
        if let Ok(error) = self.errors.try_recv() {
            return Err(error);
        }
        Ok(self.refresh.try_iter().last())
    }

    pub(super) fn reset_processing(&self) -> Result<(), String> {
        self.call(|plugin, _| {
            let mut plugin = lock(plugin);
            plugin
                .stop_processing()
                .map_err(|error| error.to_string())?;
            plugin.start_processing().map_err(|error| error.to_string())
        })
    }

    #[cfg(test)]
    pub(super) fn deactivate_output_for_test(&self, index: i32) -> Result<(), String> {
        self.call(move |plugin, _| {
            let mut plugin = lock(plugin);
            plugin.stop_processing().map_err(|e| e.to_string())?;
            let result = plugin
                .set_bus_active(
                    vst3_host::audio::MediaType::Audio,
                    vst3_host::audio::BusDirection::Output,
                    index,
                    false,
                )
                .map_err(|e| e.to_string());
            let resume = plugin.start_processing().map_err(|e| e.to_string());
            result.and(resume)
        })
    }

    pub(super) fn shutdown(&mut self) {
        if self.removed {
            return;
        }
        self.removed = true;
        let instance_id = self.instance_id;
        // Removing one instance never joins/stops the shared owner, and native
        // teardown never waits on the renderer's command/audio deadline.
        let _ = self.commands.send(Box::new(move |entries| {
            entries.remove(&instance_id);
        }));
    }
}

impl Drop for ControlOwner {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn close(editor: &mut Option<PluginWindow>) {
    if let Some(mut editor) = editor.take() {
        editor.close();
    }
}

fn open(
    plugin: &SharedPlugin,
    editor: &mut Option<PluginWindow>,
    hidden: bool,
) -> Result<(), String> {
    if editor.as_ref().is_some_and(PluginWindow::is_open) {
        return Ok(());
    }
    close(editor);
    #[cfg(target_os = "windows")]
    {
        let mut window = PluginWindow::new(plugin.clone());
        if hidden {
            window.open_hidden().map_err(|e| e.to_string())?;
        } else {
            window.open().map_err(|e| e.to_string())?;
        }
        *editor = Some(window);
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (plugin, hidden);
        Err("Native editors are currently enabled on Windows only".into())
    }
}

fn load(
    descriptor: &PluginDescriptor,
    sample_rate: f64,
    block_size: usize,
    role: ControlRole,
) -> Result<(Plugin, BusAudioBuffers, PluginDescriptor), String> {
    let mut host = Vst3Host::builder()
        .sample_rate(sample_rate)
        .block_size(block_size)
        .input_channels(if matches!(role, ControlRole::Effect) {
            2
        } else {
            0
        })
        .output_channels(2)
        .build()
        .map_err(|e| e.to_string())?;
    let mut plugin = if descriptor.class_id.is_empty() {
        host.load_plugin(&descriptor.path)
    } else {
        host.load_plugin_class(&descriptor.path, &descriptor.class_id)
    }
    .map_err(|error| format!("Could not load {}: {error}", descriptor.name))?;
    if matches!(role, ControlRole::Instrument) {
        if !plugin.info().has_midi_input {
            return Err(format!("{} has no MIDI input", plugin.info().name));
        }
        // This host feeds event bus 0 and reads audio output 0 explicitly. Default
        // activation is a vendor hint, not a substitute for selecting these buses.
        plugin
            .set_bus_active(
                vst3_host::audio::MediaType::Event,
                vst3_host::audio::BusDirection::Input,
                0,
                true,
            )
            .map_err(|e| e.to_string())?;
    }
    plugin
        .set_bus_active(
            vst3_host::audio::MediaType::Audio,
            vst3_host::audio::BusDirection::Output,
            0,
            true,
        )
        .map_err(|e| e.to_string())?;
    configure_role_buses(&mut plugin, role)?;
    plugin.start_processing().map_err(|e| e.to_string())?;
    let buffers = plugin
        .create_bus_audio_buffers(block_size)
        .map_err(|e| e.to_string())?;
    if !buffers
        .outputs
        .iter()
        .any(|bus| bus.active && !bus.channels.is_empty())
    {
        return Err("VST3 processor has no active audio output".into());
    }
    let info = plugin.info();
    let descriptor = PluginDescriptor {
        path: descriptor.path.clone(),
        class_id: info.uid.clone(),
        name: info.name.clone(),
        vendor: info.vendor.clone(),
        category: info.category.clone(),
    };
    Ok((plugin, buffers, descriptor))
}

fn configure_role_buses(plugin: &mut Plugin, role: ControlRole) -> Result<(), String> {
    match role {
        ControlRole::Instrument => activate_mt_outputs(plugin),
        ControlRole::Effect => configure_effect_buses(plugin),
    }
}

/// Read actual VST3 bus roles. Main input/output zero are required; the first
/// mono/stereo auxiliary input is the external detector. Other bus slots remain
/// present but inactive. Control-voltage buses must never reach an audio route.
fn configure_effect_buses(plugin: &mut Plugin) -> Result<(), String> {
    use vst3_host::audio::{BusDirection, MediaType};
    let info = plugin.bus_info().map_err(|error| error.to_string())?;
    let sidechain = effect_bus_selection(&info)?;
    let was_processing = plugin.is_processing();
    if was_processing {
        plugin
            .stop_processing()
            .map_err(|error| error.to_string())?;
    }
    let configured = (|| {
        for index in 0..info.audio_inputs.len() {
            plugin
                .set_bus_active(
                    MediaType::Audio,
                    BusDirection::Input,
                    index as i32,
                    index == 0 || Some(index) == sidechain,
                )
                .map_err(|error| error.to_string())?;
        }
        for index in 0..info.audio_outputs.len() {
            plugin
                .set_bus_active(
                    MediaType::Audio,
                    BusDirection::Output,
                    index as i32,
                    index == 0,
                )
                .map_err(|error| error.to_string())?;
        }
        for (direction, count) in [
            (BusDirection::Input, info.event_inputs.len()),
            (BusDirection::Output, info.event_outputs.len()),
        ] {
            for index in 0..count {
                plugin
                    .set_bus_active(MediaType::Event, direction, index as i32, false)
                    .map_err(|error| error.to_string())?;
            }
        }
        Ok(())
    })();
    let resumed = if was_processing {
        plugin.start_processing().map_err(|error| error.to_string())
    } else {
        Ok(())
    };
    configured.and(resumed)
}

fn effect_bus_selection(info: &vst3_host::discovery::BusLayout) -> Result<Option<usize>, String> {
    let total_channels: i64 = info
        .audio_inputs
        .iter()
        .chain(&info.audio_outputs)
        .map(|bus| i64::from(bus.channel_count.max(0)))
        .sum();
    if info.audio_inputs.len() > 16
        || info.audio_outputs.len() > 16
        || info
            .audio_inputs
            .iter()
            .chain(&info.audio_outputs)
            .any(|bus| !(0..=32).contains(&bus.channel_count))
        || total_channels > 128
    {
        return Err("VST3 effect exceeds the supported bus/channel resource limit".into());
    }
    let usable_main = |bus: Option<&vst3_host::discovery::BusInfo>| {
        bus.is_some_and(|bus| {
            bus.bus_type == 0 && (1..=2).contains(&bus.channel_count) && bus.flags & 2 == 0
        })
    };
    if !usable_main(info.audio_inputs.first()) || !usable_main(info.audio_outputs.first()) {
        return Err("VST3 effects require mono/stereo main audio input and output bus 0".into());
    }
    Ok(info
        .audio_inputs
        .iter()
        .enumerate()
        .position(|(index, bus)| {
            index > 0
                && bus.bus_type == 1
                && (1..=2).contains(&bus.channel_count)
                && bus.flags & 2 == 0
        }))
}

/// MT's one instance supplies separate stereo outputs for its drum mixer. Keep
/// every advertised output available when a preset or native I/O request changes
/// the component, while leaving other instruments' bus policy unchanged.
fn activate_mt_outputs(plugin: &mut Plugin) -> Result<(), String> {
    if !plugin.info().uid.eq_ignore_ascii_case(MT_OUTPUT_CLASS_ID) {
        return Ok(());
    }
    let output_count = plugin
        .audio_bus_layout()
        .map_err(|e| e.to_string())?
        .outputs
        .len();
    let was_processing = plugin.is_processing();
    if was_processing {
        plugin.stop_processing().map_err(|e| e.to_string())?;
    }
    let activation = (0..output_count).try_for_each(|index| {
        plugin
            .set_bus_active(
                vst3_host::audio::MediaType::Audio,
                vst3_host::audio::BusDirection::Output,
                index as i32,
                true,
            )
            .map_err(|e| e.to_string())
    });
    // Resume the same component even if one vendor activation call failed.
    let resume = if was_processing {
        plugin.start_processing().map_err(|e| e.to_string())
    } else {
        Ok(())
    };
    activation.and(resume)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread::ThreadId;

    #[test]
    fn effect_bus_selection_uses_aux_role_not_the_second_input() {
        let bus = |bus_type, channel_count, flags| vst3_host::discovery::BusInfo {
            bus_type,
            channel_count,
            flags,
            name: String::new(),
        };
        let mut layout = vst3_host::discovery::BusLayout {
            audio_inputs: vec![bus(0, 2, 1), bus(0, 2, 0), bus(1, 2, 0)],
            audio_outputs: vec![bus(0, 2, 1)],
            ..Default::default()
        };
        assert_eq!(effect_bus_selection(&layout).unwrap(), Some(2));
        layout.audio_inputs[2].flags = 2; // A control voltage is not audio.
        assert_eq!(effect_bus_selection(&layout).unwrap(), None);
        layout.audio_inputs[0].flags = 2;
        assert!(effect_bus_selection(&layout).is_err());
    }

    #[test]
    fn effect_bus_selection_rejects_large_storage_before_allocation() {
        let mut layout = vst3_host::discovery::BusLayout::default();
        let main = vst3_host::discovery::BusInfo {
            bus_type: 0,
            channel_count: 2,
            ..Default::default()
        };
        layout.audio_inputs.push(main.clone());
        layout.audio_outputs.push(main);
        assert_eq!(effect_bus_selection(&layout).unwrap(), None);
        layout.audio_inputs.push(vst3_host::discovery::BusInfo {
            channel_count: i32::MAX,
            ..Default::default()
        });
        assert!(effect_bus_selection(&layout).is_err());
        layout.audio_inputs[0].channel_count = 6;
        layout.audio_inputs.pop();
        assert!(effect_bus_selection(&layout).is_err());
    }

    struct FakeNative {
        owner: ThreadId,
        value: usize,
        removed: Sender<ThreadId>,
    }

    impl Drop for FakeNative {
        fn drop(&mut self) {
            assert_eq!(self.owner, thread::current().id());
            self.removed.send(thread::current().id()).unwrap();
        }
    }

    #[test]
    fn shared_owner_routes_instances_and_drops_on_the_initialization_thread() {
        let (commands, incoming) = unbounded::<OwnerJob<FakeNative>>();
        let owner = thread::spawn(move || run_owner(incoming, |_| {}));
        let (removed, removals) = unbounded();
        let (answer, replies) = bounded(1);
        let first = uuid::Uuid::new_v4();
        let second = uuid::Uuid::new_v4();
        commands
            .send(Box::new(move |entries| {
                let owner = thread::current().id();
                entries.insert(
                    first,
                    FakeNative {
                        owner,
                        value: 3,
                        removed: removed.clone(),
                    },
                );
                entries.insert(
                    second,
                    FakeNative {
                        owner,
                        value: 7,
                        removed,
                    },
                );
                answer.send(owner).unwrap();
            }))
            .unwrap();
        let initialized = replies.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_ne!(initialized, thread::current().id());
        let (answer, replies) = bounded(1);
        commands
            .send(Box::new(move |entries| {
                entries.get_mut(&second).unwrap().value += 10;
                entries.remove(&second);
                let first = entries.get_mut(&first).unwrap();
                first.value += 1;
                answer
                    .send((thread::current().id(), first.value, entries.len()))
                    .unwrap();
            }))
            .unwrap();
        assert_eq!(
            replies.recv_timeout(Duration::from_secs(2)).unwrap(),
            (initialized, 4, 1)
        );
        assert_eq!(
            removals.recv_timeout(Duration::from_secs(2)).unwrap(),
            initialized
        );
        drop(commands);
        owner.join().unwrap();
        assert_eq!(
            removals.recv_timeout(Duration::from_secs(2)).unwrap(),
            initialized
        );
        assert!(removals.try_recv().is_err());
    }

    #[test]
    fn shared_owner_services_messages_with_no_editor_or_instrument() {
        let (commands, incoming) = unbounded::<OwnerJob<FakeNative>>();
        let (ticks, ticked) = bounded(1);
        let owner = thread::spawn(move || {
            run_owner(incoming, |entries| {
                assert!(entries.is_empty());
                let _ = ticks.try_send(thread::current().id());
            })
        });
        assert_eq!(
            ticked.recv_timeout(Duration::from_secs(2)).unwrap(),
            owner.thread().id()
        );
        drop(commands);
        owner.join().unwrap();
    }

    fn assert_abandoned_reply_is_removed(reply_already_sent: bool) {
        let (commands, incoming) = unbounded::<OwnerJob<Arc<FakeNative>>>();
        let owner = thread::spawn(move || run_owner(incoming, |_| {}));
        let owner_thread = owner.thread().id();
        let (ready, loaded) = bounded(1);
        let (removed, removals) = bounded(1);
        let (continue_load, may_load) = bounded(1);
        let (published, did_publish) = bounded(1);
        let instance = uuid::Uuid::new_v4();
        commands
            .send(Box::new(move |entries| {
                may_load.recv().unwrap();
                let native = Arc::new(FakeNative {
                    owner: thread::current().id(),
                    value: 0,
                    removed,
                });
                publish_owned(entries, instance, native.clone(), native, ready);
                published.send(()).unwrap();
            }))
            .unwrap();
        if reply_already_sent {
            continue_load.send(()).unwrap();
            did_publish.recv_timeout(Duration::from_secs(2)).unwrap();
        }
        // Use the production timeout/cancellation order, including an unconsumed
        // native Arc in a reply which raced with the caller's timeout.
        abandon_owned(&commands, instance, loaded);
        if !reply_already_sent {
            continue_load.send(()).unwrap();
        }
        assert_eq!(
            removals.recv_timeout(Duration::from_secs(2)).unwrap(),
            owner_thread
        );
        let (answer, count) = bounded(1);
        commands
            .send(Box::new(move |entries| answer.send(entries.len()).unwrap()))
            .unwrap();
        assert_eq!(count.recv_timeout(Duration::from_secs(2)).unwrap(), 0);
        drop(commands);
        owner.join().unwrap();
    }

    #[test]
    fn late_native_load_after_timeout_leaves_no_owner_entry() {
        assert_abandoned_reply_is_removed(false);
    }

    #[test]
    fn timeout_drops_a_racing_native_reply_before_owner_teardown() {
        assert_abandoned_reply_is_removed(true);
    }

    #[test]
    fn shutdown_enqueues_removal_without_waiting_for_a_busy_native_owner() {
        let (commands, incoming) = unbounded::<OwnerJob<OwnerEntry>>();
        let (blocked, is_blocked) = bounded(1);
        let (release, released) = bounded(1);
        let owner = thread::spawn(move || run_owner(incoming, |_| {}));
        commands
            .send(Box::new(move |_| {
                blocked.send(()).unwrap();
                released.recv_timeout(Duration::from_secs(2)).unwrap();
            }))
            .unwrap();
        is_blocked.recv_timeout(Duration::from_secs(2)).unwrap();
        let (error_sender, errors) = unbounded();
        let (_, refresh) = bounded(1);
        let mut control = ControlOwner {
            commands: commands.clone(),
            instance_id: uuid::Uuid::new_v4(),
            removed: false,
            errors,
            error_sender,
            refresh,
            status: Arc::default(),
        };
        let started = Instant::now();
        control.shutdown();
        assert!(started.elapsed() < Duration::from_millis(100));
        control.shutdown();
        release.send(()).unwrap();
        let (answer, result) = bounded(1);
        commands
            .send(Box::new(move |entries| answer.send(entries.len()).unwrap()))
            .unwrap();
        assert_eq!(result.recv_timeout(Duration::from_secs(2)).unwrap(), 0);
        drop(control);
        drop(commands);
        owner.join().unwrap();
    }

    #[test]
    #[ignore = "Requires installed, licensed BBC Piano content via DAW_TEST_BBC_REFERENCE"]
    fn native_bbc_two_editors_share_owner_and_first_survives_second_removal() {
        use crate::plugins::{PluginInstrument, PluginNoteEvent};
        let reference_path = std::env::var("DAW_TEST_BBC_REFERENCE").unwrap();
        let reference: crate::model::PluginRef =
            serde_json::from_slice(&std::fs::read(reference_path).unwrap()).unwrap();
        assert!(!reference.state.is_empty());
        let descriptor = PluginDescriptor {
            path: reference.path.into(),
            class_id: reference.class_id,
            name: reference.name,
            vendor: "Spitfire Audio".into(),
            category: "Instrument|Sampler".into(),
        };
        let mut first = PluginInstrument::load(&descriptor, 48_000.0, 256).unwrap();
        first.load_state(&reference.state).unwrap();
        first.control.open_editor(true).unwrap();
        let first_owner = first
            .control
            .call(|_, _| Ok(thread::current().id()))
            .unwrap();
        let mut second = PluginInstrument::load(&descriptor, 48_000.0, 256).unwrap();
        second.load_state(&reference.state).unwrap();
        second.control.open_editor(true).unwrap();
        let second_owner = second
            .control
            .call(|_, _| Ok(thread::current().id()))
            .unwrap();
        assert_eq!(first_owner, second_owner);
        assert!(first.editor_is_open() && second.editor_is_open());
        fn audible(instrument: &mut PluginInstrument, pitch: u8) -> f32 {
            let started = Instant::now();
            let mut peak = 0.0_f32;
            let mut left = [0.0; 256];
            let mut right = [0.0; 256];
            let mut block = 0;
            while started.elapsed() < Duration::from_secs(5) {
                let events = if block % 94 == 0 {
                    vec![PluginNoteEvent {
                        note: pitch,
                        velocity: 0.75,
                        on: true,
                        offset: 0,
                    }]
                } else if block % 94 == 70 {
                    vec![PluginNoteEvent {
                        note: pitch,
                        velocity: 0.0,
                        on: false,
                        offset: 0,
                    }]
                } else {
                    Vec::new()
                };
                instrument.service_editor().unwrap();
                instrument
                    .process(&mut left, &mut right, &events, 120.0, block * 256, true)
                    .unwrap();
                assert!(left.iter().chain(&right).all(|sample| sample.is_finite()));
                peak = left
                    .iter()
                    .chain(&right)
                    .fold(peak, |peak, value| peak.max(value.abs()));
                block += 1;
                if peak > 1e-4 && block > 94 {
                    break;
                }
                thread::sleep(Duration::from_millis(5));
            }
            instrument.panic().unwrap();
            peak
        }
        let first_peak = audible(&mut first, 60);
        let second_peak = audible(&mut second, 64);
        assert!(
            first_peak > 1e-4 && second_peak > 1e-4,
            "Both BBC instances must produce real content: first={first_peak}, second={second_peak}"
        );
        drop(second);
        // Wait for teardown on the owner using the surviving instance's next
        // command, then verify both its controller and actual sound still work.
        assert_eq!(
            first
                .control
                .call(|_, _| Ok(thread::current().id()))
                .unwrap(),
            first_owner
        );
        assert!(first.editor_is_open());
        let after_removal_peak = audible(&mut first, 67);
        assert!(after_removal_peak > 1e-4, "Removing BBC 2 silenced BBC 1");
        first.close_editor();
        eprintln!(
            "BBC two-instance peaks={first_peak},{second_peak},{after_removal_peak}; same_owner=true; hidden_editors=true"
        );
    }
}
