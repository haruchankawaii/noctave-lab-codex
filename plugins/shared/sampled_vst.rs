// The host owns VST3 pointers and buffer lengths. Keep raw ABI access here,
// away from the synthesizer, and reject missing or incompatible buffers.
#![allow(non_snake_case, unsafe_op_in_unsafe_fn)]

use std::{
    cell::{Cell, RefCell},
    ffi::{CStr, c_char, c_void},
    ptr,
    rc::Rc,
    sync::Mutex,
    sync::atomic::{AtomicU32, Ordering},
};
use vst3::{Class, ComPtr, ComRef, ComWrapper, Steinberg::Vst::*, Steinberg::*};

use crate::{
    bank::Bank,
    patch::{EDITABLE_END, P, PARAMS, PRESETS, Patch},
    profile::{
        self, BANK_RESOURCE, CONTROLLER_ID, Engine, PROCESSOR_ID, STATE_EXTRAS, STATE_MAGIC,
        SUBCATEGORY, TAIL_SECONDS,
    },
};

pub(crate) use crate::profile::NAME;
const VENDOR: &str = "Noctave Lab";
const LIST_ID: ProgramListID = 1;
const LEGACY_STATE_SIZE: usize = 8 + 4 * EDITABLE_END;
const STATE_SIZE: usize = LEGACY_STATE_SIZE + 4 * STATE_EXTRAS.len();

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

pub(crate) fn encode(patch: Patch) -> [u8; STATE_SIZE] {
    let mut bytes = [0; STATE_SIZE];
    bytes[..8].copy_from_slice(STATE_MAGIC);
    for (destination, value) in bytes[8..LEGACY_STATE_SIZE]
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(patch.0)
    {
        *destination = value.to_le_bytes();
    }
    for (chunk, &(_, id)) in bytes[LEGACY_STATE_SIZE..]
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(STATE_EXTRAS)
    {
        *chunk = patch.0[id as usize].to_le_bytes();
    }
    bytes
}

fn state_extras(version: u8) -> impl Iterator<Item = usize> {
    STATE_EXTRAS
        .iter()
        .filter_map(move |&(since, id)| (version >= since).then_some(id as usize))
}

fn state_size(version: u8) -> usize {
    LEGACY_STATE_SIZE + 4 * state_extras(version).count()
}

pub(crate) fn decode(bytes: &[u8]) -> Option<Patch> {
    let version = profile::state_version(bytes.get(..8)?)?;
    if bytes.len() != state_size(version) {
        return None;
    }
    let mut patch = Patch::from_program(0);
    let ids = (0..EDITABLE_END).chain(state_extras(version));
    for (id, chunk) in ids.zip(bytes[8..].as_chunks::<4>().0) {
        let value = f32::from_le_bytes(*chunk);
        if !(0.0..=1.0).contains(&value) {
            return None;
        }
        let value = profile::migrate_parameter(version, id, value);
        if !patch.apply(id, value) {
            return None;
        }
    }
    Some(patch)
}

unsafe fn load_state(stream: *mut IBStream) -> Option<Patch> {
    let stream = ComRef::from_raw(stream)?;
    let mut data = [0u8; STATE_SIZE];
    let mut at = 0;
    let mut size = 8;
    loop {
        let mut read = 0;
        let remaining = size - at;
        let result = stream.read(data[at..].as_mut_ptr().cast(), remaining as i32, &mut read);
        if result != kResultOk || read <= 0 || read as usize > remaining {
            return None;
        }
        at += read as usize;
        if at == 8 {
            size = state_size(profile::state_version(&data[..8])?);
        }
        if at == size {
            break;
        }
    }
    decode(&data[..size])
}

unsafe fn store_state(stream: *mut IBStream, patch: Patch) -> tresult {
    let Some(stream) = ComRef::from_raw(stream) else {
        return kInvalidArgument;
    };
    let mut data = encode(patch);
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

struct Processor {
    engine: Mutex<Engine>,
    rate: AtomicU32,
}

impl Class for Processor {
    type Interfaces = (IComponent, IAudioProcessor, IProcessContextRequirements);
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
            (media == MediaTypes_::kAudio && dir == BusDirections_::kOutput)
                || (media == MediaTypes_::kEvent && dir == BusDirections_::kInput),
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
        info.channelCount = if audio { 2 } else { 16 };
        copy_text(if audio { "Stereo Out" } else { "MIDI In" }, &mut info.name);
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
        if state == 0
            && let Ok(mut engine) = self.engine.lock()
        {
            engine.reset();
        }
        kResultOk
    }

    unsafe fn setState(&self, stream: *mut IBStream) -> tresult {
        let Some(patch) = load_state(stream) else {
            return kInvalidArgument;
        };
        let Ok(mut engine) = self.engine.lock() else {
            return kResultFalse;
        };
        engine.load_patch(patch);
        kResultOk
    }

    unsafe fn getState(&self, stream: *mut IBStream) -> tresult {
        let patch = match self.engine.lock() {
            Ok(engine) => engine.patch,
            Err(_) => return kResultFalse,
        };
        store_state(stream, patch)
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

unsafe fn next_event(list: Option<ComRef<'_, IEventList>>, index: i32) -> Option<Event> {
    let list = list?;
    if index >= list.getEventCount() {
        return None;
    }
    let mut event: Event = std::mem::zeroed();
    (list.getEvent(index, &mut event) == kResultOk).then_some(event)
}

// Sample instruments without a beat clock keep their existing free-running timing.
#[allow(dead_code)]
trait FreeRunning {
    const NEEDS_TEMPO: bool = false;
    fn host_tempo(&mut self, _tempo: Option<f64>) {}
}
impl FreeRunning for Engine {}

impl IProcessContextRequirementsTrait for Processor {
    unsafe fn getProcessContextRequirements(&self) -> u32 {
        if Engine::NEEDS_TEMPO {
            IProcessContextRequirements_::Flags_::kNeedTempo as u32
        } else {
            0
        }
    }
}

impl IAudioProcessorTrait for Processor {
    unsafe fn setBusArrangements(
        &self,
        _inputs: *mut SpeakerArrangement,
        ins: i32,
        outputs: *mut SpeakerArrangement,
        outs: i32,
    ) -> tresult {
        if ins == 0 && outs == 1 && outputs.as_ref() == Some(&SpeakerArr::kStereo) {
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
        if dir != BusDirections_::kOutput || index != 0 {
            return kInvalidArgument;
        }
        let Some(arr) = arr.as_mut() else {
            return kInvalidArgument;
        };
        *arr = SpeakerArr::kStereo;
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
        0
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
        if engine.prepare(rate).is_err() {
            return kResultFalse;
        }
        self.rate.store(rate.to_bits(), Ordering::Relaxed);
        kResultOk
    }

    unsafe fn setProcessing(&self, state: TBool) -> tresult {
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
        let output = if let Some(bus) = bus.as_ref().filter(|_| frames > 0) {
            if bus.numChannels != 2 || bus.__field0.channelBuffers32.is_null() {
                return kInvalidArgument;
            }
            let channels = bus.__field0.channelBuffers32;
            let [left, right] = [*channels, *channels.add(1)];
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
                bus.silenceFlags = 3;
            }
            return kResultOk;
        };
        if Engine::NEEDS_TEMPO {
            let tempo = data
                .processContext
                .as_ref()
                .filter(|c| c.state & ProcessContext_::StatesAndFlags_::kTempoValid as u32 != 0)
                .map(|c| c.tempo);
            engine.host_tempo(tempo);
        }
        profile::process_mode(&mut engine, data.processMode == ProcessModes_::kOffline);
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
            for (id, queue) in queues.iter().enumerate() {
                if queue.at != usize::MAX {
                    active[count] = id;
                    count += 1;
                }
            }
        }
        let list = ComRef::from_raw(data.inputEvents);
        let mut event_index = 0;
        let mut event = next_event(list, event_index);
        let mut silence = true;
        for frame in 0..frames.max(1) {
            // IDs are ordered, so simultaneous automated overrides follow a program change.
            for &id in &active[..count] {
                let queue = &mut queues[id];
                while queue.at <= frame {
                    engine.parameter(id, queue.value as f32);
                    queue.next(frames);
                }
            }
            while let Some(current) = event.filter(|event| {
                (event.sampleOffset.max(0) as usize).min(frames.saturating_sub(1)) <= frame
            }) {
                if current.busIndex == 0
                    && current.r#type == Event_::EventTypes_::kNoteOnEvent as u16
                {
                    let note = current.__field0.noteOn;
                    engine.note_on(
                        note.pitch,
                        note.channel,
                        note.noteId,
                        note.velocity,
                        note.tuning,
                    );
                } else if current.busIndex == 0
                    && current.r#type == Event_::EventTypes_::kNoteOffEvent as u16
                {
                    let note = current.__field0.noteOff;
                    engine.note_off(note.pitch, note.channel, note.noteId);
                }
                event_index += 1;
                event = next_event(list, event_index);
            }
            if frame < frames {
                let [l, r] = engine.sample();
                silence &= l == 0.0 && r == 0.0;
                if let Some([left, right]) = output {
                    left.add(frame).write(l);
                    right.add(frame).write(r);
                }
            }
        }
        if let Some(bus) = bus {
            bus.silenceFlags = if silence { 3 } else { 0 };
        }
        kResultOk
    }

    unsafe fn getTailSamples(&self) -> u32 {
        (f32::from_bits(self.rate.load(Ordering::Relaxed)) * TAIL_SECONDS) as u32
    }
}

pub(crate) struct EditorState {
    pub patch: Cell<Patch>,
    handler: RefCell<Option<ComPtr<IComponentHandler>>>,
}

impl EditorState {
    fn set(&self, id: usize, value: f32) -> bool {
        let mut patch = self.patch.get();
        if !patch.apply(id, value) {
            return false;
        }
        self.patch.set(patch);
        true
    }

    #[cfg(windows)]
    pub fn edit(&self, id: usize, normalized: f32) {
        if self
            .patch
            .get()
            .0
            .get(id)
            .is_none_or(|&current| current == normalized)
            || !self.set(id, normalized)
        {
            return;
        }
        let handler = self.handler.borrow().clone();
        if let Some(handler) = handler {
            unsafe {
                let value = f64::from(self.patch.get().0[id]);
                handler.beginEdit(id as u32);
                handler.performEdit(id as u32, value);
                handler.endEdit(id as u32);
                if id == P::Program as usize {
                    handler.restartComponent(RestartFlags_::kParamValuesChanged);
                }
            }
        }
    }
}

struct Controller(Rc<EditorState>);

impl Class for Controller {
    type Interfaces = (IEditController, IUnitInfo, IMidiMapping);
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
        let Some(patch) = load_state(stream) else {
            return kInvalidArgument;
        };
        self.0.patch.set(patch);
        kResultOk
    }

    unsafe fn setState(&self, stream: *mut IBStream) -> tresult {
        self.setComponentState(stream)
    }

    unsafe fn getState(&self, stream: *mut IBStream) -> tresult {
        store_state(stream, self.0.patch.get())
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
        info.stepCount = parameter.steps;
        info.defaultNormalizedValue = f64::from(Patch::from_program(0).0[index as usize]);
        info.flags = kCanAutomate;
        if index as usize == P::Program as usize {
            info.flags |= kIsProgramChange | kIsList;
        }
        if index as usize >= P::Bend as usize
            && !STATE_EXTRAS.iter().any(|&(_, param)| param as i32 == index)
        {
            info.flags = kIsHidden;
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
        if id as usize == P::Program as usize {
            copy_text(PRESETS[parameter.plain(value as f32) as usize].name, text);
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
        let parsed = if id as usize == P::Program as usize {
            PRESETS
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

impl IMidiMappingTrait for Controller {
    unsafe fn getMidiControllerAssignment(
        &self,
        bus: i32,
        channel: i16,
        cc: CtrlNumber,
        id: *mut ParamID,
    ) -> tresult {
        let Some(id) = id
            .as_mut()
            .filter(|_| bus == 0 && (0..16).contains(&channel))
        else {
            return kInvalidArgument;
        };
        let Some(parameter) = profile::controller_parameter(cc) else {
            return kResultFalse;
        };
        *id = parameter as u32;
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
        info.programCount = PRESETS.len() as i32;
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
            PRESETS.get(index as usize),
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
            PRESETS.get(index as usize),
            text.as_mut().filter(|_| list == LIST_ID && !key.is_null()),
        ) else {
            return kInvalidArgument;
        };
        if CStr::from_ptr(key) == c"MusicalInstrument" {
            copy_text(preset.category, text);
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

#[cfg(windows)]
fn bank_path() -> Option<std::path::PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::LibraryLoader::{
        GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
        GetModuleFileNameW, GetModuleHandleExW,
    };
    let mut module = ptr::null_mut();
    let mut path = vec![0u16; 32_768];
    let length = unsafe {
        if GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            GetPluginFactory as *const u16,
            &mut module,
        ) == 0
        {
            return None;
        }
        GetModuleFileNameW(module, path.as_mut_ptr(), path.len() as u32) as usize
    };
    if length == 0 || length >= path.len() {
        return None;
    }
    let dll = std::path::PathBuf::from(std::ffi::OsString::from_wide(&path[..length]));
    Some(
        dll.parent()?
            .parent()?
            .join("Resources")
            .join(BANK_RESOURCE),
    )
}

#[cfg(not(windows))]
fn bank_path() -> Option<std::path::PathBuf> {
    None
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
            PROCESSOR_ID => {
                let Some(path) = bank_path() else {
                    return kResultFalse;
                };
                let Ok(bank) = Bank::shared(&path) else {
                    return kResultFalse;
                };
                ComWrapper::new(Processor {
                    engine: Mutex::new(Engine::new(bank, 48_000.0)),
                    rate: AtomicU32::new(48_000.0f32.to_bits()),
                })
                .to_com_ptr::<FUnknown>()
            }
            CONTROLLER_ID => ComWrapper::new(Controller(Rc::new(EditorState {
                patch: Cell::new(Patch::from_program(0)),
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
            if index == 0 { SUBCATEGORY } else { "" },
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
    crate::bank::clear_shared();
    true
}

#[unsafe(no_mangle)]
extern "system" fn GetPluginFactory() -> *mut IPluginFactory {
    ComWrapper::new(Factory)
        .to_com_ptr::<IPluginFactory>()
        .map_or(ptr::null_mut(), ComPtr::into_raw)
}
