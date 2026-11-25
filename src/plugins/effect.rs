//! Stereo VST3 inserts with an independent, explicitly activated auxiliary bus.
//! The controller and native resource owner is shared with instruments. The
//! hardware callback never creates, processes, or destroys a plug-in instance.
use super::{PluginDescriptor, PluginParameter, control};
use crate::automation::{AutomationLane, AutomationTarget};
use std::sync::{Arc, Mutex, Weak};
use vst3_host::{AudioBusBuffer, BusAudioBuffers, Plugin};

pub struct PluginEffect {
    instance_id: uuid::Uuid,
    plugin: Option<Arc<Mutex<Plugin>>>,
    control: control::ControlOwner,
    buffers: BusAudioBuffers,
    descriptor: PluginDescriptor,
    max_block_size: usize,
    automation: Vec<AutomatableParameter>,
    snapshot: Weak<()>,
}

struct AutomatableParameter {
    id: u32,
    base: f64,
    active: bool,
}

impl PluginEffect {
    pub fn load(
        descriptor: &PluginDescriptor,
        sample_rate: f64,
        block_size: usize,
    ) -> Result<Self, String> {
        if !sample_rate.is_finite()
            || !(8_000.0..=384_000.0).contains(&sample_rate)
            || !(1..=65_536).contains(&block_size)
        {
            return Err("Invalid VST3 effect sample rate or block size".into());
        }
        if descriptor.is_instrument() {
            return Err("Choose an audio effect rather than an instrument for an insert".into());
        }
        let (control, plugin, buffers, descriptor) = control::ControlOwner::spawn_for_role(
            descriptor,
            sample_rate,
            block_size,
            control::ControlRole::Effect,
        )?;
        validate_layout(&buffers)?;
        Ok(Self {
            instance_id: uuid::Uuid::new_v4(),
            plugin: Some(plugin),
            control,
            buffers,
            descriptor,
            max_block_size: block_size,
            automation: Vec::new(),
            snapshot: Weak::new(),
        })
    }

    pub fn descriptor(&self) -> &PluginDescriptor {
        &self.descriptor
    }

    pub fn instance_id(&self) -> uuid::Uuid {
        self.instance_id
    }

    pub fn has_sidechain(&self) -> bool {
        auxiliary_index(&self.buffers).is_some()
    }

    pub fn has_native_editor(&self) -> bool {
        self.control.has_editor()
    }

    pub fn editor_is_open(&self) -> bool {
        self.control.editor_is_open()
    }

    pub fn open_editor(&mut self) -> Result<(), String> {
        self.control.open_editor(false)
    }

    pub fn close_editor(&mut self) {
        let _ = self.control.close_editor();
    }

    pub(crate) fn request_editor(&self, open: bool) -> Result<(), String> {
        self.control.request_editor(open)
    }

    /// Nonblocking polling; layout reconfiguration is completed on the UI owner.
    pub fn service_editor(&mut self) -> Result<(), String> {
        if let Some(buffers) = self.control.poll()? {
            validate_layout(&buffers)?;
            self.buffers = buffers;
        }
        Ok(())
    }

    /// Process main stereo audio in place. Mono plug-in inputs receive the
    /// channel average; mono outputs are duplicated. Missing detector audio is
    /// silence, never the main input. The dry slice survives a process error.
    #[allow(clippy::too_many_arguments)]
    pub fn process(
        &mut self,
        frames: &mut [[f32; 2]],
        sidechain: Option<&[[f32; 2]]>,
        bpm: f64,
        sample_position: i64,
        beat: f64,
        playing: bool,
    ) -> Result<(), String> {
        self.process_automated(frames, sidechain, bpm, sample_position, beat, playing, None)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn process_automated(
        &mut self,
        frames: &mut [[f32; 2]],
        sidechain: Option<&[[f32; 2]]>,
        bpm: f64,
        sample_position: i64,
        beat: f64,
        playing: bool,
        automation: Option<(uuid::Uuid, &[AutomationLane], &[f64])>,
    ) -> Result<(), String> {
        if frames.is_empty()
            || frames.len() > self.max_block_size
            || sidechain.is_some_and(|key| key.len() != frames.len())
            || !bpm.is_finite()
            || bpm <= 0.0
            || !beat.is_finite()
        {
            return Err("VST3 effect buffers or transport are invalid".into());
        }
        self.service_editor()?;
        if sidechain.is_some() && !self.has_sidechain() {
            return Err("This VST3 effect has no mono/stereo auxiliary sidechain input".into());
        }
        prepare_audio(&mut self.buffers, frames, sidechain)?;
        let plugin = self.plugin.as_ref().expect("Live VST3 effect");
        {
            let mut plugin = plugin.lock().unwrap_or_else(|poison| poison.into_inner());
            plugin.set_tempo(bpm).map_err(|error| error.to_string())?;
            plugin
                .set_playing(playing)
                .map_err(|error| error.to_string())?;
            plugin
                .set_sample_position(sample_position)
                .map_err(|error| error.to_string())?;
            plugin
                .set_musical_position(beat)
                .map_err(|error| error.to_string())?;
            if self.snapshot.strong_count() == 0 {
                let automation = automation.filter(|_| playing);
                for parameter in &mut self.automation {
                    let lane = automation.and_then(|(effect, lanes, beats)| {
                        let target = AutomationTarget::VstParameter { effect, parameter: parameter.id };
                        lanes.iter().find(|lane| lane.target == target && !lane.bypassed && !lane.points.is_empty())
                            .map(|lane| (lane, beats))
                    });
                    if let Some((lane, beats)) = lane {
                        let mut queued = Ok(());
                        lane.processor_points(beats, |offset, value| {
                            if queued.is_ok() {
                                queued = plugin.queue_automation_point(parameter.id, value, offset as i32);
                            }
                        });
                        queued.map_err(|error| error.to_string())?;
                        parameter.active = true;
                    } else if parameter.active {
                        plugin.queue_automation_point(parameter.id, parameter.base, 0).map_err(|error| error.to_string())?;
                        parameter.active = false;
                    }
                }
            }
            plugin
                .process_bus_audio(&mut self.buffers)
                .map_err(|error| error.to_string())?;
        }
        copy_output(&self.buffers, frames)
    }

    pub fn parameters(&self) -> Result<Vec<PluginParameter>, String> {
        self.control.parameters()
    }

    pub(crate) fn refresh_automation_parameters(&mut self) {
        self.automation = self.parameters().unwrap_or_default().into_iter()
            .filter(|p| p.can_automate && !p.read_only && (0.0..=1.0).contains(&p.value))
            .map(|p| AutomatableParameter { id: p.id, base: p.value, active: false })
            .collect();
    }

    pub(crate) fn suspend_automation_for_snapshot(&mut self) -> Result<Arc<()>, String> {
        if self.automation.iter().any(|parameter| parameter.active) {
            let mut plugin = self.plugin.as_ref().expect("Live VST3 effect")
                .lock().unwrap_or_else(|poison| poison.into_inner());
            for parameter in &mut self.automation {
                if parameter.active {
                    plugin.queue_automation_point(parameter.id, parameter.base, 0).map_err(|error| error.to_string())?;
                    parameter.active = false;
                }
            }
        }
        let guard = Arc::new(());
        self.snapshot = Arc::downgrade(&guard);
        Ok(guard)
    }

    pub(crate) fn request_parameters(
        &self,
    ) -> Result<control::Response<Vec<PluginParameter>>, String> {
        self.control.request_parameters()
    }

    pub fn set_parameter(&mut self, id: u32, value: f64) -> Result<(), String> {
        if !value.is_finite() || !(0.0..=1.0).contains(&value) {
            return Err("VST3 effect parameters must be normalized to 0.0..=1.0".into());
        }
        self.plugin
            .as_ref()
            .expect("Live VST3 effect")
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .set_parameter(id, value)
            .map_err(|error| error.to_string())?;
        if let Some(parameter) = self.automation.iter_mut().find(|parameter| parameter.id == id) {
            parameter.base = value;
        }
        Ok(())
    }

    pub fn save_state(&self) -> Result<Vec<u8>, String> {
        self.control.save_state()
    }

    pub(crate) fn request_state(&self) -> Result<control::Response<Vec<u8>>, String> {
        self.control.request_state()
    }

    /// Deliver queued parameter points before an asynchronous snapshot without
    /// advancing the processor's audio or project clocks.
    pub(crate) fn flush_pending_parameters(&mut self) -> Result<(), String> {
        let original_frames = self.buffers.block_size;
        for bus in self
            .buffers
            .inputs
            .iter_mut()
            .chain(&mut self.buffers.outputs)
        {
            for channel in &mut bus.channels {
                channel.clear();
            }
        }
        self.buffers.block_size = 0;
        let result = self
            .plugin
            .as_ref()
            .expect("Live VST3 effect")
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .process_bus_audio(&mut self.buffers)
            .map_err(|error| error.to_string());
        self.buffers.block_size = original_frames;
        for bus in self
            .buffers
            .inputs
            .iter_mut()
            .chain(&mut self.buffers.outputs)
        {
            for channel in &mut bus.channels {
                channel.resize(original_frames, 0.0);
            }
        }
        result
    }

    pub fn load_state(&mut self, state: &[u8]) -> Result<(), String> {
        let buffers = self.control.load_state_for_role(
            state,
            self.max_block_size,
            control::ControlRole::Effect,
        )?;
        validate_layout(&buffers)?;
        self.buffers = buffers;
        Ok(())
    }

    pub fn prepare_offline_render(&mut self) -> Result<(), String> {
        let buffers = self.control.prepare_offline_render(self.max_block_size)?;
        validate_layout(&buffers)?;
        self.buffers = buffers;
        Ok(())
    }

    /// Reset DSP history on seek without replacing the component or controller.
    pub fn reset(&mut self) -> Result<(), String> {
        self.control.reset_processing()
    }

    pub fn latency_samples(&self) -> u32 {
        self.control.latency_samples()
    }

    pub fn tail_samples(&self) -> u32 {
        self.control.tail_samples()
    }

    pub fn set_time_signature(&mut self, numerator: i32, denominator: i32) -> Result<(), String> {
        self.plugin
            .as_ref()
            .expect("Live VST3 effect")
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .set_time_signature(numerator, denominator)
            .map_err(|error| error.to_string())
    }
}

impl Drop for PluginEffect {
    fn drop(&mut self) {
        drop(self.plugin.take());
        self.control.shutdown();
    }
}

fn auxiliary_index(buffers: &BusAudioBuffers) -> Option<usize> {
    buffers
        .inputs
        .iter()
        .enumerate()
        .skip(1)
        .find(|(_, bus)| bus.active && !bus.channels.is_empty())
        .map(|(index, _)| index)
}

fn validate_layout(buffers: &BusAudioBuffers) -> Result<(), String> {
    let valid_main = |bus: Option<&AudioBusBuffer>| {
        bus.is_some_and(|bus| bus.active && (1..=2).contains(&bus.channels.len()))
    };
    if !valid_main(buffers.inputs.first()) || !valid_main(buffers.outputs.first()) {
        return Err("VST3 effect main bus became unavailable or requires more than stereo".into());
    }
    if buffers
        .inputs
        .iter()
        .skip(1)
        .any(|bus| bus.active && !(1..=2).contains(&bus.channels.len()))
        || buffers.outputs.iter().skip(1).any(|bus| bus.active)
        || buffers
            .inputs
            .iter()
            .skip(1)
            .filter(|bus| bus.active)
            .count()
            > 1
    {
        return Err("VST3 effect auxiliary bus layout is unsupported".into());
    }
    Ok(())
}

fn clean(sample: f32) -> f32 {
    if sample.is_finite() { sample } else { 0.0 }
}

fn copy_input(bus: &mut AudioBusBuffer, source: &[[f32; 2]]) {
    if bus.channels.len() == 1 {
        for (destination, frame) in bus.channels[0].iter_mut().zip(source) {
            *destination = clean(clean(frame[0]) * 0.5 + clean(frame[1]) * 0.5);
        }
    } else {
        for (channel, samples) in bus.channels.iter_mut().take(2).enumerate() {
            for (destination, frame) in samples.iter_mut().zip(source) {
                *destination = clean(frame[channel]);
            }
        }
    }
}

fn prepare_audio(
    buffers: &mut BusAudioBuffers,
    main: &[[f32; 2]],
    key: Option<&[[f32; 2]]>,
) -> Result<(), String> {
    validate_layout(buffers)?;
    let aux = auxiliary_index(buffers);
    for bus in buffers.inputs.iter_mut().chain(&mut buffers.outputs) {
        for channel in &mut bus.channels {
            channel.resize(main.len(), 0.0);
            channel.fill(0.0);
        }
    }
    buffers.block_size = main.len();
    copy_input(&mut buffers.inputs[0], main);
    if let (Some(index), Some(key)) = (aux, key) {
        copy_input(&mut buffers.inputs[index], key);
    }
    Ok(())
}

fn copy_output(buffers: &BusAudioBuffers, frames: &mut [[f32; 2]]) -> Result<(), String> {
    let output = buffers
        .outputs
        .first()
        .ok_or("VST3 effect output disappeared")?;
    if !output.active
        || !(1..=2).contains(&output.channels.len())
        || output
            .channels
            .iter()
            .any(|channel| channel.len() < frames.len())
    {
        return Err("VST3 effect returned an invalid output block".into());
    }
    for (index, frame) in frames.iter_mut().enumerate() {
        *frame = [
            clean(output.channels[0][index]),
            clean(output.channels[usize::from(output.channels.len() > 1)][index]),
        ];
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use vst3_host::{AudioBusConfig, AudioBusLayout};

    fn buffers(main: usize, aux: Option<usize>, out: usize) -> BusAudioBuffers {
        let mut inputs = vec![AudioBusConfig {
            channel_count: main,
            active: true,
        }];
        if let Some(channels) = aux {
            // An inactive slot must not shift the real auxiliary bus index.
            inputs.push(AudioBusConfig {
                channel_count: 2,
                active: false,
            });
            inputs.push(AudioBusConfig {
                channel_count: channels,
                active: true,
            });
        }
        BusAudioBuffers::new(
            &AudioBusLayout {
                inputs,
                outputs: vec![AudioBusConfig {
                    channel_count: out,
                    active: true,
                }],
            },
            256,
            48_000.0,
        )
    }

    #[test]
    fn effect_main_and_auxiliary_buses_never_share_samples() {
        let mut buffers = buffers(2, Some(2), 2);
        let main = [[0.25, -0.5]; 32];
        let key = [[0.8, 0.4]; 32];
        prepare_audio(&mut buffers, &main, Some(&key)).unwrap();
        assert_eq!(auxiliary_index(&buffers), Some(2));
        assert_eq!(buffers.inputs[0].channels[0], [0.25; 32]);
        assert_eq!(buffers.inputs[0].channels[1], [-0.5; 32]);
        assert!(
            buffers.inputs[1]
                .channels
                .iter()
                .flatten()
                .all(|sample| *sample == 0.0)
        );
        assert_eq!(buffers.inputs[2].channels[0], [0.8; 32]);
        assert_eq!(buffers.inputs[2].channels[1], [0.4; 32]);
        prepare_audio(&mut buffers, &main, None).unwrap();
        assert!(
            buffers.inputs[2]
                .channels
                .iter()
                .flatten()
                .all(|sample| *sample == 0.0)
        );
    }

    #[test]
    fn effect_mono_downmix_and_output_duplication_are_explicit() {
        let mut buffers = buffers(1, Some(1), 1);
        prepare_audio(&mut buffers, &[[0.75, -0.25]; 8], Some(&[[0.6, 0.2]; 8])).unwrap();
        assert_eq!(buffers.inputs[0].channels[0], [0.25; 8]);
        assert_eq!(buffers.inputs[2].channels[0], [0.4; 8]);
        buffers.outputs[0].channels[0].fill(0.33);
        let mut output = [[0.0; 2]; 8];
        copy_output(&buffers, &mut output).unwrap();
        assert_eq!(output, [[0.33; 2]; 8]);
    }

    #[test]
    fn effect_variable_blocks_reuse_storage_and_clear_every_bus() {
        let mut buffers = buffers(2, Some(2), 2);
        let allocation = buffers.inputs[0].channels[0].as_ptr();
        for count in [256, 11, 128, 1, 256] {
            for bus in buffers.inputs.iter_mut().chain(&mut buffers.outputs) {
                for channel in &mut bus.channels {
                    channel.fill(0.8);
                }
            }
            prepare_audio(&mut buffers, &vec![[0.1, -0.2]; count], None).unwrap();
            assert_eq!(buffers.inputs[0].channels[0].as_ptr(), allocation);
            assert_eq!(buffers.block_size, count);
            assert!(
                buffers
                    .outputs
                    .iter()
                    .flat_map(|bus| &bus.channels)
                    .flatten()
                    .all(|sample| *sample == 0.0)
            );
            assert!(
                buffers
                    .inputs
                    .iter()
                    .skip(1)
                    .flat_map(|bus| &bus.channels)
                    .flatten()
                    .all(|sample| *sample == 0.0)
            );
        }
    }

    #[test]
    fn effect_nonfinite_audio_is_silenced_and_failed_output_retains_dry() {
        let mut buffers = buffers(2, None, 2);
        prepare_audio(&mut buffers, &[[f32::NAN, f32::INFINITY]; 4], None).unwrap();
        assert!(
            buffers.inputs[0]
                .channels
                .iter()
                .flatten()
                .all(|sample| *sample == 0.0)
        );
        buffers.outputs[0].channels[0].fill(f32::NEG_INFINITY);
        buffers.outputs[0].channels[1].fill(0.2);
        let mut output = [[0.5; 2]; 4];
        copy_output(&buffers, &mut output).unwrap();
        assert_eq!(output, [[0.0, 0.2]; 4]);
        buffers.outputs[0].channels[1].clear();
        output.fill([0.5; 2]);
        assert!(copy_output(&buffers, &mut output).is_err());
        assert_eq!(output, [[0.5; 2]; 4]);
    }

    #[test]
    fn effect_rejects_surround_and_multiple_active_auxiliary_buses() {
        assert!(validate_layout(&buffers(6, None, 2)).is_err());
        assert!(validate_layout(&buffers(2, Some(4), 2)).is_err());
        let mut multiple = buffers(2, Some(2), 2);
        multiple.inputs[1].active = true;
        assert!(validate_layout(&multiple).is_err());
    }

    #[test]
    fn effect_category_does_not_misclassify_instruments() {
        let descriptor = |category: &str| PluginDescriptor {
            path: "none.vst3".into(),
            class_id: String::new(),
            name: "Test".into(),
            vendor: String::new(),
            category: category.into(),
        };
        assert!(descriptor("Fx|Restoration").is_effect());
        assert!(descriptor("fx|Dynamics").is_effect());
        assert!(!descriptor("Instrument|Fx").is_effect());
        assert!(!descriptor("Audio Module Class").is_effect());
    }

    #[test]
    #[ignore = "Requires an installed VST3 audio effect via NOCTAVE_TEST_VST3_FX; never opens an editor/device"]
    fn installed_effect_processes_audio_state_parameters_and_offline_without_replacement() {
        let path = std::env::var("NOCTAVE_TEST_VST3_FX").expect("Set NOCTAVE_TEST_VST3_FX");
        let descriptor = super::super::probe_descriptors(std::path::Path::new(&path))
            .unwrap()
            .into_iter()
            .find(PluginDescriptor::is_effect)
            .expect("Audio effect class");
        let mut effect = PluginEffect::load(&descriptor, 48_000.0, 256).unwrap();
        let instance = effect.instance_id();
        let mut peak = 0.0_f32;
        for block in 0..188 {
            let mut frames = (0..256)
                .map(|frame| {
                    let time = (block * 256 + frame) as f32 / 48_000.0;
                    [
                        (time * 440.0 * std::f32::consts::TAU).sin() * 0.25,
                        (time * 660.0 * std::f32::consts::TAU).sin() * 0.2,
                    ]
                })
                .collect::<Vec<_>>();
            effect
                .process(
                    &mut frames,
                    None,
                    120.0,
                    block * 256,
                    block as f64 / 93.75,
                    true,
                )
                .unwrap();
            assert!(frames.iter().flatten().all(|sample| sample.is_finite()));
            peak = frames
                .iter()
                .flatten()
                .fold(peak, |peak, sample| peak.max(sample.abs()));
        }
        assert!(peak > 0.001, "Actual plug-in must process audible input");
        let before = effect.parameters().unwrap();
        let state = effect.save_state().unwrap();
        assert!(!state.is_empty());
        if let Some(parameter) = before.iter().find(|parameter| !parameter.read_only) {
            let changed = if parameter.value > 0.5 { 0.0 } else { 1.0 };
            effect.set_parameter(parameter.id, changed).unwrap();
            effect.flush_pending_parameters().unwrap();
            let edited = effect.parameters().unwrap();
            assert!(
                edited
                    .iter()
                    .any(|item| item.id == parameter.id && (item.value - changed).abs() < 0.01)
            );
        }
        effect.load_state(&state).unwrap();
        let restored = effect.parameters().unwrap();
        for parameter in &before {
            assert!(
                restored
                    .iter()
                    .any(|item| item.id == parameter.id
                        && (item.value - parameter.value).abs() < 0.01)
            );
        }
        effect.prepare_offline_render().unwrap();
        effect.reset().unwrap();
        assert_eq!(effect.instance_id(), instance);
        let mut tail = [[0.0; 2]; 23];
        effect
            .process(&mut tail, None, 90.0, 0, 0.0, false)
            .unwrap();
        assert!(tail.iter().flatten().all(|sample| sample.is_finite()));
        if !effect.has_sidechain() {
            let dry = [[0.25; 2]; 23];
            tail = dry;
            assert!(
                effect
                    .process(&mut tail, Some(&dry), 90.0, 23, 0.01, true)
                    .is_err()
            );
            assert_eq!(tail, dry);
        }
        println!(
            "VST3 FX {}: peak={peak}, parameters={}, state_bytes={}, latency={}, tail={}, sidechain={}, instance preserved",
            effect.descriptor().name,
            before.len(),
            state.len(),
            effect.latency_samples(),
            effect.tail_samples(),
            effect.has_sidechain()
        );
    }
}
