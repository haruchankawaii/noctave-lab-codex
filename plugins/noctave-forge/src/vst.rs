// The host owns VST3 pointers and buffer lengths. Keep raw ABI access here,
// away from the guitar processor, and reject missing or incompatible buffers.
#![allow(non_snake_case, unsafe_op_in_unsafe_fn)]

use std::{
    cell::{Cell, RefCell},
    ffi::{CStr, c_char, c_void},
    ptr,
    rc::Rc,
    sync::Mutex,
    sync::atomic::{AtomicU32, Ordering},
};
use vst3::{Class, ComPtr, ComRef, ComWrapper, Steinberg::Vst::*, Steinberg::*, uid};

use crate::{Assets, CHANNEL, Engine, MIDI, Monitor, NAM, PARAMS, Patch, bank as presets, factory};
use std::collections::HashMap;
use std::sync::{
    Arc, OnceLock, Weak,
    atomic::{AtomicU64, AtomicUsize},
};
pub(crate) const NAME: &str = "Noctave Forge";
const VENDOR: &str = "Noctave Lab";
const PROCESSOR_ID: TUID = uid(0xBC03579A, 0x41B642EC, 0xAD27CD19, 0x3BD18EB5);
const CONTROLLER_ID: TUID = uid(0xC329659E, 0x792B4CFC, 0xA9F22305, 0xD110C4F9);
const LIST_ID: ProgramListID = 1;
const STATE_SIZE: usize = 8 + 4 * PARAMS.len();
const LEGACY_SIZE: usize = 8 + 4 * crate::LEGACY;
fn copy_ascii<const N: usize>(value: &str, field: &mut [c_char; N]) {
    field.fill(0);
    for (to, from) in field[..N - 1].iter_mut().zip(value.bytes()) {
        *to = from as c_char;
    }
}

fn copy_text(value: &str, field: &mut String128) {
    field.fill(0);
    for (to, from) in field[..127].iter_mut().zip(value.encode_utf16()) {
        *to = from as TChar;
    }
}

fn encode(patch: Patch, files: &Assets) -> Option<Vec<u8>> {
    let mut data = Vec::with_capacity(STATE_SIZE + 4);
    data.extend_from_slice(b"NFORGE02");
    for v in patch.0 {
        data.extend_from_slice(&v.to_le_bytes());
    }
    let extra = if files.empty() {
        vec![]
    } else {
        serde_json::to_vec(files).ok()?
    };
    if extra.len() > crate::files::MAX_STATE {
        return None;
    }
    data.extend_from_slice(&(extra.len() as u32).to_le_bytes());
    data.extend_from_slice(&extra);
    Some(data)
}
fn state_size(header: &[u8]) -> Option<usize> {
    match header {
        b"NFORGE01" => Some(LEGACY_SIZE),
        b"NFORGE02" => Some(STATE_SIZE + 4),
        _ => None,
    }
}
fn decode(bytes: &[u8]) -> Option<(Patch, Assets)> {
    let base = state_size(bytes.get(..8)?)?;
    let files = if base == LEGACY_SIZE {
        if bytes.len() != base {
            return None;
        }
        Assets::default()
    } else {
        let len = u32::from_le_bytes(bytes.get(STATE_SIZE..base)?.try_into().ok()?) as usize;
        if len > crate::files::MAX_STATE || bytes.len() != base + len {
            return None;
        }
        if len == 0 {
            Assets::default()
        } else {
            serde_json::from_slice(&bytes[base..]).ok()?
        }
    };
    let mut patch = Patch::neutral();
    for (i, chunk) in bytes
        .get(8..base.min(STATE_SIZE))?
        .as_chunks::<4>()
        .0
        .iter()
        .enumerate()
    {
        if !patch.set_normalized(i, f32::from_le_bytes(*chunk)) {
            return None;
        }
    }
    files.check().ok()?;
    Some((patch, files))
}
unsafe fn read_exact(stream: ComRef<'_, IBStream>, data: &mut [u8]) -> Option<()> {
    let mut at = 0;
    while at < data.len() {
        let mut read = 0;
        let remaining = data.len() - at;
        let result = stream.read(data[at..].as_mut_ptr().cast(), remaining as i32, &mut read);
        if result != kResultOk || read <= 0 || read as usize > remaining {
            return None;
        }
        at += read as usize;
    }
    Some(())
}

unsafe fn load_state(stream: *mut IBStream) -> Option<(Patch, Assets)> {
    let stream = ComRef::from_raw(stream)?;
    let mut data = vec![0u8; 8];
    read_exact(stream, &mut data)?;
    let base = state_size(&data)?;
    data.resize(base, 0);
    read_exact(stream, &mut data[8..])?;
    if base != LEGACY_SIZE {
        let n = u32::from_le_bytes(data[STATE_SIZE..].try_into().ok()?) as usize;
        if n > crate::files::MAX_STATE {
            return None;
        }
        data.resize(base + n, 0);
        read_exact(stream, &mut data[base..])?;
    }
    decode(&data)
}
unsafe fn store_state(stream: *mut IBStream, patch: Patch, files: &Assets) -> tresult {
    let Some(stream) = ComRef::from_raw(stream) else {
        return kInvalidArgument;
    };
    let Some(mut data) = encode(patch, files) else {
        return kInvalidArgument;
    };
    let mut at = 0;
    while at < data.len() {
        let mut written = 0;
        let remaining = data.len() - at;
        let result = stream.write(
            data[at..].as_mut_ptr().cast(),
            remaining as i32,
            &mut written,
        );
        if result != kResultOk || written <= 0 || written as usize > remaining {
            return kResultFalse;
        }
        at += written as usize;
    }
    kResultOk
}

mod link;
use link::*;
struct Processor(Arc<Link>);
impl std::ops::Deref for Processor {
    type Target = Link;
    fn deref(&self) -> &Link {
        &self.0
    }
}
impl Class for Processor {
    type Interfaces = (
        IComponent,
        IAudioProcessor,
        IProcessContextRequirements,
        IConnectionPoint,
    );
}

impl IPluginBaseTrait for Processor {
    unsafe fn initialize(&self, _host: *mut FUnknown) -> tresult {
        kResultOk
    }
    unsafe fn terminate(&self) -> tresult {
        kResultOk
    }
}

impl IComponentTrait for Processor {
    unsafe fn getControllerClassId(&self, id: *mut TUID) -> tresult {
        let Some(id) = id.as_mut() else {
            return kInvalidArgument;
        };
        *id = CONTROLLER_ID;
        kResultOk
    }

    unsafe fn setIoMode(&self, _mode: IoMode) -> tresult {
        kResultOk
    }

    unsafe fn getBusCount(&self, media: MediaType, dir: BusDirection) -> i32 {
        i32::from(
            media == MediaTypes_::kAudio
                && (dir == BusDirections_::kInput || dir == BusDirections_::kOutput)
                || media == MediaTypes_::kEvent && dir == BusDirections_::kInput,
        )
    }

    unsafe fn getBusInfo(
        &self,
        media: MediaType,
        dir: BusDirection,
        index: i32,
        info: *mut BusInfo,
    ) -> tresult {
        if index != 0 || self.getBusCount(media, dir) != 1 {
            return kInvalidArgument;
        }
        let Some(info) = info.as_mut() else {
            return kInvalidArgument;
        };
        let audio = media == MediaTypes_::kAudio;
        info.mediaType = media;
        info.direction = dir;
        let mono = if dir == BusDirections_::kInput {
            self.mono_input.load(Ordering::Relaxed)
        } else {
            self.mono_output.load(Ordering::Relaxed)
        };
        info.channelCount = if !audio {
            16
        } else if mono {
            1
        } else {
            2
        };
        copy_text(
            if !audio {
                "Foot controller"
            } else if mono && dir == BusDirections_::kInput {
                "Guitar DI"
            } else if mono {
                "Mono Out"
            } else if dir == BusDirections_::kOutput {
                "Stereo Out"
            } else {
                "Stereo In"
            },
            &mut info.name,
        );
        info.busType = BusTypes_::kMain;
        info.flags = BusInfo_::BusFlags_::kDefaultActive as u32;
        kResultOk
    }

    unsafe fn getRoutingInfo(
        &self,
        _source: *mut RoutingInfo,
        _target: *mut RoutingInfo,
    ) -> tresult {
        kNotImplemented
    }

    unsafe fn activateBus(
        &self,
        media: MediaType,
        dir: BusDirection,
        index: i32,
        _active: TBool,
    ) -> tresult {
        if index == 0 && self.getBusCount(media, dir) != 0 {
            kResultOk
        } else {
            kInvalidArgument
        }
    }

    unsafe fn setActive(&self, state: TBool) -> tresult {
        if state == 0 {
            self.stop_preview()
        }
        if state == 0
            && let Ok(mut engine) = self.engine.lock()
        {
            engine.reset();
        }
        kResultOk
    }

    unsafe fn setState(&self, stream: *mut IBStream) -> tresult {
        let Some((patch, files)) = load_state(stream) else {
            return kInvalidArgument;
        };
        if !self.install(&files) {
            return kInvalidArgument;
        }
        let Ok(mut engine) = self.engine.lock() else {
            return kResultFalse;
        };
        engine.set_patch(patch);
        engine.reset();
        self.sync_latency(&engine);
        kResultOk
    }

    unsafe fn getState(&self, stream: *mut IBStream) -> tresult {
        let (patch, files) = match self.engine.lock() {
            Ok(engine) => (engine.patch, engine.files().clone()),
            Err(_) => return kResultFalse,
        };
        store_state(stream, patch, &files)
    }
}

#[derive(Clone, Copy)]
struct Queue {
    pointer: *mut IParamValueQueue,
    point: i32,
    len: i32,
    at: usize,
    value: f64,
}

impl Queue {
    const EMPTY: Self = Self {
        pointer: ptr::null_mut(),
        point: 0,
        len: 0,
        at: usize::MAX,
        value: 0.0,
    };

    unsafe fn next(&mut self, frames: usize) {
        self.at = usize::MAX;
        if self.point < self.len
            && let Some(queue) = ComRef::from_raw(self.pointer)
        {
            let mut offset = 0;
            if queue.getPoint(self.point, &mut offset, &mut self.value) == kResultOk {
                self.at = (offset.max(0) as usize).min(frames.saturating_sub(1));
            }
            self.point += 1;
        }
    }
}

impl IAudioProcessorTrait for Processor {
    unsafe fn setBusArrangements(
        &self,
        inputs: *mut SpeakerArrangement,
        ins: i32,
        outputs: *mut SpeakerArrangement,
        outs: i32,
    ) -> tresult {
        if ins == 1
            && outs == 1
            && let (Some(&input), Some(&output)) = (inputs.as_ref(), outputs.as_ref())
            && matches!(input, SpeakerArr::kMono | SpeakerArr::kStereo)
            && matches!(output, SpeakerArr::kMono | SpeakerArr::kStereo)
        {
            self.mono_input
                .store(input == SpeakerArr::kMono, Ordering::Relaxed);
            self.mono_output
                .store(output == SpeakerArr::kMono, Ordering::Relaxed);
            kResultOk
        } else {
            kResultFalse
        }
    }

    unsafe fn getBusArrangement(
        &self,
        dir: BusDirection,
        index: i32,
        arr: *mut SpeakerArrangement,
    ) -> tresult {
        if self.getBusCount(MediaTypes_::kAudio, dir) != 1 || index != 0 {
            return kInvalidArgument;
        }
        let Some(arr) = arr.as_mut() else {
            return kInvalidArgument;
        };
        let mono = if dir == BusDirections_::kInput {
            self.mono_input.load(Ordering::Relaxed)
        } else {
            self.mono_output.load(Ordering::Relaxed)
        };
        *arr = if mono {
            SpeakerArr::kMono
        } else {
            SpeakerArr::kStereo
        };
        kResultOk
    }

    unsafe fn canProcessSampleSize(&self, format: i32) -> tresult {
        if format == SymbolicSampleSizes_::kSample32 {
            kResultOk
        } else {
            kResultFalse
        }
    }

    unsafe fn getLatencySamples(&self) -> u32 {
        self.latency.load(Ordering::Relaxed) as u32
    }

    unsafe fn setupProcessing(&self, setup: *mut ProcessSetup) -> tresult {
        let Some(setup) = setup.as_ref() else {
            return kInvalidArgument;
        };
        if !(8_000.0..=384_000.0).contains(&setup.sampleRate)
            || self.canProcessSampleSize(setup.symbolicSampleSize) != kResultOk
        {
            return kInvalidArgument;
        }
        let Ok(mut engine) = self.engine.lock() else {
            return kResultFalse;
        };
        let rate = setup.sampleRate as f32;
        self.stop_preview();
        engine.prepare(rate);
        self.sync_latency(&engine);
        self.rate.store(rate.to_bits(), Ordering::Relaxed);
        kResultOk
    }

    unsafe fn setProcessing(&self, state: TBool) -> tresult {
        if state == 0 {
            self.stop_preview()
        }
        if state == 0
            && let Ok(mut engine) = self.engine.try_lock()
        {
            engine.reset();
        }
        kResultOk
    }

    unsafe fn process(&self, data: *mut ProcessData) -> tresult {
        let Some(data) = data.as_mut() else {
            return kInvalidArgument;
        };
        if !(0..=1_048_576).contains(&data.numSamples)
            || self.canProcessSampleSize(data.symbolicSampleSize) != kResultOk
        {
            return kInvalidArgument;
        }
        let frames = data.numSamples as usize;
        let bus = if data.numOutputs == 1 {
            data.outputs.as_mut()
        } else {
            None
        };
        let mono_output = self.mono_output.load(Ordering::Relaxed);
        let silent_flags = if mono_output { 1 } else { 3 };
        let output = if let Some(bus) = bus.as_ref().filter(|_| frames > 0) {
            if bus.numChannels != (if mono_output { 1 } else { 2 })
                || bus.__field0.channelBuffers32.is_null()
            {
                return kInvalidArgument;
            }
            let channels = bus.__field0.channelBuffers32;
            let [left, right] = [*channels, *channels.add(usize::from(!mono_output))];
            if left.is_null() || right.is_null() {
                return kInvalidArgument;
            }
            Some([left, right])
        } else {
            None
        };
        let Ok(mut engine) = self.engine.try_lock() else {
            if let Some(output) = output {
                for channel in output {
                    channel.write_bytes(0, frames);
                }
            }
            if let Some(bus) = bus {
                bus.silenceFlags = silent_flags;
            }
            return kResultOk;
        };
        use ProcessContext_::StatesAndFlags_::{kTempoValid, kTimeSigValid};
        let mut tempo = 0.;
        if let Some(context) = data.processContext.as_ref() {
            let bpm = if context.state & kTempoValid as u32 != 0 && context.tempo.is_finite() {
                context.tempo as f32
            } else {
                0.
            };
            let meter = if context.state & kTimeSigValid as u32 != 0 {
                (context.timeSigNumerator, context.timeSigDenominator)
            } else {
                (4, 4)
            };
            engine.transport(bpm, meter);
            tempo = bpm;
        } else {
            engine.transport(0., (4, 4));
        }

        let mut queues = [Queue::EMPTY; PARAMS.len()];
        let mut active = [0usize; PARAMS.len()];
        let mut count = 0;
        if let Some(params) = ComRef::from_raw(data.inputParameterChanges) {
            for i in 0..params.getParameterCount() {
                let pointer = params.getParameterData(i);
                let Some(queue) = ComRef::from_raw(pointer) else {
                    continue;
                };
                let id = queue.getParameterId() as usize;
                if let Some(slot) = queues.get_mut(id) {
                    *slot = Queue {
                        pointer,
                        len: queue.getPointCount(),
                        ..Queue::EMPTY
                    };
                    slot.next(frames);
                }
            }
            let order = presets::SELECTORS
                .map(|param| param as usize)
                .into_iter()
                .chain((0..PARAMS.len()).filter(|&id| !presets::is_selection(id)));
            for id in order {
                if queues[id].at != usize::MAX {
                    active[count] = id;
                    count += 1;
                }
            }
        }
        let input = if frames > 0 && data.numInputs == 1 {
            let Some(bus) = data.inputs.as_ref() else {
                return kInvalidArgument;
            };
            let ch = bus.__field0.channelBuffers32;
            let right = usize::from(!self.mono_input.load(Ordering::Relaxed));
            if bus.numChannels != (right + 1) as i32
                || ch.is_null()
                || (*ch).is_null()
                || (*ch.add(right)).is_null()
            {
                return kInvalidArgument;
            }
            Some([*ch, *ch.add(right)])
        } else {
            None
        };
        // Only a live, idle host may audition a DI. Never inject demo
        // material during playback, a recording or an offline export.
        let busy = data.processMode != ProcessModes_::kRealtime
            || data.processContext.as_ref().is_none_or(|ctx| {
                ctx.state
                    & (ProcessContext_::StatesAndFlags_::kPlaying
                        | ProcessContext_::StatesAndFlags_::kRecording) as u32
                    != 0
            });
        if busy && frames > 0 {
            self.stop_preview()
        }
        let mut silence = true;
        let mut frame = 0;
        let mut buffer = [[0.; crate::neural::CHUNK]; 2];
        let mut stereo = [[0.; 2]; crate::neural::CHUNK];
        let rate = f32::from_bits(self.rate.load(Ordering::Relaxed));
        while frame < frames.max(1) {
            let mut end = (frame + stereo.len()).min(frames);
            for &id in &active[..count] {
                let queue = &mut queues[id];
                while queue.at <= frame {
                    engine.set_param(id, queue.value as f32);
                    queue.next(frames);
                }
                end = end.min(queue.at);
            }
            if frame == frames {
                break;
            }
            let n = end - frame;
            // Copy before writing to support in-place and crossed stereo buses.
            for (j, x) in stereo[..n].iter_mut().enumerate() {
                *x = input.map_or([0.; 2], |channels| channels.map(|p| *p.add(frame + j)));
            }
            if busy || !self.render_preview(&mut stereo[..n], rate, engine.patch, tempo) {
                engine.process(&mut stereo[..n]);
            }
            for (j, [l, r]) in stereo[..n].iter().copied().enumerate() {
                if mono_output {
                    let mono = (l + r) * 0.5;
                    silence &= mono == 0.;
                    buffer[0][j] = mono;
                } else {
                    silence &= l == 0. && r == 0.;
                    buffer[0][j] = l;
                    buffer[1][j] = r;
                }
            }
            if let Some(out) = output {
                for ch in 0..if mono_output { 1 } else { 2 } {
                    out[ch]
                        .add(frame)
                        .copy_from_nonoverlapping(buffer[ch].as_ptr(), n);
                }
            }
            frame = end;
        }
        self.latency
            .store(engine.latency_frames(), Ordering::Relaxed);
        if let Some(bus) = bus {
            bus.silenceFlags = if silence { silent_flags } else { 0 };
        }
        kResultOk
    }

    unsafe fn getTailSamples(&self) -> u32 {
        (f32::from_bits(self.rate.load(Ordering::Relaxed)) * 24.0) as u32
    }
}

impl IProcessContextRequirementsTrait for Processor {
    unsafe fn getProcessContextRequirements(&self) -> u32 {
        (IProcessContextRequirements_::Flags_::kNeedTempo
            | IProcessContextRequirements_::Flags_::kNeedTransportState
            | IProcessContextRequirements_::Flags_::kNeedTimeSignature) as u32
    }
}

pub(crate) struct EditorState {
    pub patch: Cell<Patch>,
    pub files: RefCell<Assets>,
    link: RefCell<Weak<Link>>,
    handler: RefCell<Option<ComPtr<IComponentHandler>>>,
}

impl EditorState {
    fn set(&self, id: usize, value: f32) -> bool {
        let mut patch = self.patch.get();
        if !presets::set_parameter(&mut patch, id, value) {
            return false;
        }
        self.patch.set(patch);
        true
    }

    #[cfg(windows)]
    pub fn edit(&self, id: usize, normalized: f32) {
        let before = self.patch.get();
        if !self.set(id, normalized) || self.patch.get() == before {
            return;
        }
        let handler = self.handler.borrow().clone();
        if let Some(handler) = handler {
            unsafe {
                let value = f64::from(self.patch.get().0[id]);
                handler.beginEdit(id as u32);
                handler.performEdit(id as u32, value);
                handler.endEdit(id as u32);
                if presets::is_selection(id) || (crate::SWITCH..crate::N).contains(&id) {
                    handler.restartComponent(RestartFlags_::kParamValuesChanged);
                }
                if id == MIDI || id == CHANNEL {
                    handler.restartComponent(RestartFlags_::kMidiCCAssignmentChanged);
                }
                let updated = self.patch.get();
                if before.ix(NAM) != updated.ix(NAM) || before.ix(14) != updated.ix(14) {
                    if let Some(link) = self.link.borrow().upgrade() {
                        link.predict_latency(updated)
                    }
                    handler.restartComponent(RestartFlags_::kLatencyChanged);
                }
            }
        }
    }
}

struct Controller(Rc<EditorState>);

impl Class for Controller {
    type Interfaces = (
        IEditController,
        IUnitInfo,
        IMidiMapping,
        IConnectionPoint,
        IMidiLearn,
    );
}

impl IPluginBaseTrait for Controller {
    unsafe fn initialize(&self, _host: *mut FUnknown) -> tresult {
        kResultOk
    }
    unsafe fn terminate(&self) -> tresult {
        self.0.handler.borrow_mut().take();
        kResultOk
    }
}

unsafe fn input_text(text: *const TChar) -> Option<String> {
    if text.is_null() {
        return None;
    }
    let count = (0..128).find(|i| *text.add(*i) == 0)?;
    String::from_utf16(std::slice::from_raw_parts(text, count)).ok()
}

impl IEditControllerTrait for Controller {
    unsafe fn setComponentState(&self, stream: *mut IBStream) -> tresult {
        let Some((patch, files)) = load_state(stream) else {
            return kInvalidArgument;
        };
        self.0.patch.set(patch);
        *self.0.files.borrow_mut() = files;
        kResultOk
    }

    unsafe fn setState(&self, stream: *mut IBStream) -> tresult {
        self.setComponentState(stream)
    }

    unsafe fn getState(&self, stream: *mut IBStream) -> tresult {
        store_state(stream, self.0.patch.get(), &self.0.files.borrow())
    }

    unsafe fn getParameterCount(&self) -> i32 {
        PARAMS.len() as i32
    }

    unsafe fn getParameterInfo(&self, index: i32, info: *mut ParameterInfo) -> tresult {
        let (Some(parameter), Some(info)) = (PARAMS.get(index as usize), info.as_mut()) else {
            return kInvalidArgument;
        };
        use ParameterInfo_::ParameterFlags_::*;
        info.id = index as u32;
        info.unitId = kRootUnitId;
        copy_text(parameter.name, &mut info.title);
        copy_text(parameter.name, &mut info.shortTitle);
        copy_text(parameter.unit, &mut info.units);
        info.stepCount = parameter.steps();
        info.defaultNormalizedValue = f64::from(factory()[0].patch.0[index as usize]);
        info.flags = kCanAutomate;
        if index as usize == 0 {
            info.flags |= kIsProgramChange | kIsList;
        }
        if index == 14 {
            info.flags |= kIsBypass;
        }
        kResultOk
    }

    unsafe fn getParamStringByValue(&self, id: u32, value: f64, text: *mut String128) -> tresult {
        let (Some(parameter), Some(text)) = (PARAMS.get(id as usize), text.as_mut()) else {
            return kInvalidArgument;
        };
        if !value.is_finite() {
            return kInvalidArgument;
        }
        if id == 0 {
            copy_text(factory()[parameter.plain(value as f32) as usize].name, text);
        } else {
            copy_text(&parameter.display(value as f32), text);
        }
        kResultOk
    }

    unsafe fn getParamValueByString(&self, id: u32, text: *mut TChar, value: *mut f64) -> tresult {
        let (Some(parameter), Some(text), Some(value)) =
            (PARAMS.get(id as usize), input_text(text), value.as_mut())
        else {
            return kInvalidArgument;
        };
        let parsed = if id == 0 {
            factory()
                .iter()
                .position(|p| p.name.eq_ignore_ascii_case(text.trim()))
                .map(|i| parameter.normalized(i as f32))
        } else {
            parameter.parse(&text)
        };
        let Some(parsed) = parsed else {
            return kInvalidArgument;
        };
        *value = f64::from(parsed);
        kResultOk
    }

    unsafe fn normalizedParamToPlain(&self, id: u32, value: f64) -> f64 {
        PARAMS
            .get(id as usize)
            .filter(|_| value.is_finite())
            .map_or(0.0, |p| f64::from(p.plain(value as f32)))
    }

    unsafe fn plainParamToNormalized(&self, id: u32, plain: f64) -> f64 {
        PARAMS
            .get(id as usize)
            .filter(|_| plain.is_finite())
            .map_or(0.0, |p| f64::from(p.normalized(plain as f32)))
    }

    unsafe fn getParamNormalized(&self, id: u32) -> f64 {
        f64::from(
            self.0
                .patch
                .get()
                .0
                .get(id as usize)
                .copied()
                .unwrap_or(0.0),
        )
    }

    unsafe fn setParamNormalized(&self, id: u32, value: f64) -> tresult {
        if self.0.set(id as usize, value as f32) {
            kResultOk
        } else {
            kInvalidArgument
        }
    }

    unsafe fn setComponentHandler(&self, handler: *mut IComponentHandler) -> tresult {
        *self.0.handler.borrow_mut() = ComRef::from_raw(handler).map(|h| h.to_com_ptr());
        kResultOk
    }

    unsafe fn createView(&self, name: FIDString) -> *mut IPlugView {
        #[cfg(windows)]
        if !name.is_null() && CStr::from_ptr(name) == c"editor" {
            return crate::view::create(self.0.clone());
        }
        let _ = name;
        ptr::null_mut()
    }
}

impl IMidiLearnTrait for Controller {
    unsafe fn onLiveMIDIControllerInput(&self, bus: i32, ch: i16, cc: CtrlNumber) -> tresult {
        if bus != 0 || !(0..16).contains(&ch) || !(0..128).contains(&cc) {
            return kResultFalse;
        }
        if self
            .0
            .monitor()
            .is_some_and(|m| m.receive_cc(&self.0.patch.get(), ch as u8, cc as u8))
        {
            kResultOk
        } else {
            kResultFalse
        }
    }
}
impl IMidiMappingTrait for Controller {
    unsafe fn getMidiControllerAssignment(
        &self,
        bus: i32,
        channel: i16,
        cc: CtrlNumber,
        id: *mut ParamID,
    ) -> tresult {
        let Some(id) = id.as_mut().filter(|_| bus == 0) else {
            return kInvalidArgument;
        };
        if !(0..16).contains(&channel) || !(0..128).contains(&cc) {
            return kResultFalse;
        }
        let Some(value) =
            self.0
                .files
                .borrow()
                .midi
                .mapping(&self.0.patch.get(), channel as u8, cc as u8)
        else {
            return kResultFalse;
        };
        *id = value as u32;
        kResultOk
    }
}

impl IUnitInfoTrait for Controller {
    unsafe fn getUnitCount(&self) -> i32 {
        1
    }
    unsafe fn getUnitInfo(&self, index: i32, info: *mut UnitInfo) -> tresult {
        let Some(info) = info.as_mut().filter(|_| index == 0) else {
            return kInvalidArgument;
        };
        info.id = kRootUnitId;
        info.parentUnitId = kNoParentUnitId;
        info.programListId = LIST_ID;
        copy_text(NAME, &mut info.name);
        kResultOk
    }
    unsafe fn getProgramListCount(&self) -> i32 {
        1
    }
    unsafe fn getProgramListInfo(&self, index: i32, info: *mut ProgramListInfo) -> tresult {
        let Some(info) = info.as_mut().filter(|_| index == 0) else {
            return kInvalidArgument;
        };
        info.id = LIST_ID;
        info.programCount = presets::COUNT as i32;
        copy_text("Factory Presets", &mut info.name);
        kResultOk
    }
    unsafe fn getProgramName(
        &self,
        list: ProgramListID,
        index: i32,
        text: *mut String128,
    ) -> tresult {
        let (Some(preset), Some(text)) = (
            factory().get(index as usize),
            text.as_mut().filter(|_| list == LIST_ID),
        ) else {
            return kInvalidArgument;
        };
        copy_text(preset.name, text);
        kResultOk
    }
    unsafe fn getProgramInfo(
        &self,
        list: ProgramListID,
        index: i32,
        key: FIDString,
        text: *mut String128,
    ) -> tresult {
        let (Some(preset), Some(text)) = (
            factory().get(index as usize),
            text.as_mut().filter(|_| list == LIST_ID && !key.is_null()),
        ) else {
            return kInvalidArgument;
        };
        if CStr::from_ptr(key) == c"MusicalInstrument" {
            copy_text(preset.genre, text);
            return kResultOk;
        }
        kResultFalse
    }
    unsafe fn hasProgramPitchNames(&self, _list: ProgramListID, _index: i32) -> tresult {
        kResultFalse
    }
    unsafe fn getProgramPitchName(
        &self,
        _list: ProgramListID,
        _index: i32,
        _pitch: i16,
        _text: *mut String128,
    ) -> tresult {
        kResultFalse
    }
    unsafe fn getSelectedUnit(&self) -> UnitID {
        kRootUnitId
    }
    unsafe fn selectUnit(&self, unit: UnitID) -> tresult {
        if unit == kRootUnitId {
            kResultOk
        } else {
            kResultFalse
        }
    }
    unsafe fn getUnitByBus(
        &self,
        media: MediaType,
        dir: BusDirection,
        bus: i32,
        channel: i32,
        unit: *mut UnitID,
    ) -> tresult {
        let Some(unit) = unit.as_mut() else {
            return kInvalidArgument;
        };
        if media != MediaTypes_::kEvent
            || dir != BusDirections_::kInput
            || bus != 0
            || !(0..16).contains(&channel)
        {
            return kResultFalse;
        }
        *unit = kRootUnitId;
        kResultOk
    }
    unsafe fn setUnitProgramData(&self, _id: i32, _program: i32, _data: *mut IBStream) -> tresult {
        kNotImplemented
    }
}

struct Factory;

impl Class for Factory {
    type Interfaces = (IPluginFactory2,);
}

fn class(index: i32) -> Option<(TUID, &'static str)> {
    match index {
        0 => Some((PROCESSOR_ID, "Audio Module Class")),
        1 => Some((CONTROLLER_ID, "Component Controller Class")),
        _ => None,
    }
}

impl IPluginFactoryTrait for Factory {
    unsafe fn getFactoryInfo(&self, info: *mut PFactoryInfo) -> tresult {
        let Some(info) = info.as_mut() else {
            return kInvalidArgument;
        };
        copy_ascii(VENDOR, &mut info.vendor);
        copy_ascii("", &mut info.url);
        copy_ascii("", &mut info.email);
        info.flags = PFactoryInfo_::FactoryFlags_::kUnicode;
        kResultOk
    }
    unsafe fn countClasses(&self) -> i32 {
        2
    }
    unsafe fn getClassInfo(&self, index: i32, info: *mut PClassInfo) -> tresult {
        let (Some((id, category)), Some(info)) = (class(index), info.as_mut()) else {
            return kInvalidArgument;
        };
        info.cid = id;
        info.cardinality = PClassInfo_::ClassCardinality_::kManyInstances;
        copy_ascii(NAME, &mut info.name);
        copy_ascii(category, &mut info.category);
        kResultOk
    }
    unsafe fn createInstance(
        &self,
        cid: FIDString,
        iid: FIDString,
        out: *mut *mut c_void,
    ) -> tresult {
        if cid.is_null() || iid.is_null() || out.is_null() {
            return kInvalidArgument;
        }
        *out = ptr::null_mut();
        let instance = match ptr::read_unaligned(cid.cast::<TUID>()) {
            PROCESSOR_ID => ComWrapper::new(Processor(Link::new())).to_com_ptr::<FUnknown>(),
            CONTROLLER_ID => ComWrapper::new(Controller(Rc::new(EditorState {
                patch: Cell::new(factory()[0].patch),
                files: RefCell::default(),
                link: RefCell::default(),
                handler: RefCell::new(None),
            })))
            .to_com_ptr::<FUnknown>(),
            _ => return kInvalidArgument,
        };
        let Some(instance) = instance else {
            return kResultFalse;
        };
        let ptr = instance.as_ptr();
        ((*(*ptr).vtbl).queryInterface)(ptr, iid.cast_mut().cast(), out)
    }
}

impl IPluginFactory2Trait for Factory {
    unsafe fn getClassInfo2(&self, index: i32, info: *mut PClassInfo2) -> tresult {
        let (Some((id, category)), Some(info)) = (class(index), info.as_mut()) else {
            return kInvalidArgument;
        };
        info.cid = id;
        info.cardinality = PClassInfo_::ClassCardinality_::kManyInstances;
        info.classFlags = 0;
        copy_ascii(NAME, &mut info.name);
        copy_ascii(category, &mut info.category);
        copy_ascii(
            if index == 0 { "Fx|Distortion" } else { "" },
            &mut info.subCategories,
        );
        copy_ascii(VENDOR, &mut info.vendor);
        copy_ascii(env!("CARGO_PKG_VERSION"), &mut info.version);
        copy_ascii("VST 3.7", &mut info.sdkVersion);
        kResultOk
    }
}

#[cfg(windows)]
#[unsafe(no_mangle)]
extern "system" fn InitDll() -> bool {
    true
}

#[cfg(windows)]
#[unsafe(no_mangle)]
extern "system" fn ExitDll() -> bool {
    crate::view::unregister();
    true
}

#[unsafe(no_mangle)]
extern "system" fn GetPluginFactory() -> *mut IPluginFactory {
    ComWrapper::new(Factory)
        .to_com_ptr::<IPluginFactory>()
        .map_or(ptr::null_mut(), ComPtr::into_raw)
}

#[cfg(test)]
mod tests;
