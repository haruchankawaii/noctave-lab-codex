// The host owns VST3 pointers and buffer lengths. Keep raw ABI access here,
// away from the synthesizer, and reject missing or incompatible buffers.
#![allow(non_snake_case, unsafe_op_in_unsafe_fn)]

use crate::{
    bank::Library as Bank,
    contract::LEGACY,
    monitor::Monitor,
    state::{STATE_SIZE, decode, encode, size as encoded_size},
};
use std::{
    ffi::CString,
    sync::{Arc, Weak},
};
use vst3::uid;

include!("../../shared/sampled_runtime.rs");

struct Processor {
    engine: Mutex<Engine>,
    rate: AtomicU32,
    link: Arc<Monitor>,
}
impl Processor {
    fn new(bank: Arc<Bank>) -> Self {
        let link = Monitor::register();
        let mut engine = Engine::new(bank, 48000.);
        engine.monitor = Some(link.clone());
        Self {
            engine: Mutex::new(engine),
            rate: AtomicU32::new(48000f32.to_bits()),
            link,
        }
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

pub(crate) struct EditorState {
    pub patch: Cell<Patch>,
    handler: RefCell<Option<ComPtr<IComponentHandler>>>,
    pub link: RefCell<Weak<Monitor>>,
}
impl EditorState {
    pub(crate) fn new() -> Self {
        Self {
            patch: Cell::new(Patch::from_program(0)),
            handler: RefCell::new(None),
            link: RefCell::new(Weak::new()),
        }
    }
    pub(crate) fn stop_audition(&self) {
        if let Some(link) = self.link.borrow().upgrade() {
            link.stop();
        }
    }
}
impl Class for Controller {
    type Interfaces = (
        IEditController,
        IUnitInfo,
        IMidiMapping,
        IConnectionPoint,
        IRemapParamID,
    );
}

const PREVIOUS: [TUID; 4] = [
    uid(0xF79703DA, 0xFC4A47AD, 0xA2B3325E, 0x39FD50F2),
    uid(0xAEFBA40F, 0x8AF945B1, 0x8F3FC817, 0x9677EFC8),
    uid(0x949430DF, 0x84204603, 0x91204F66, 0x1BD1025C),
    uid(0xBDCB8398, 0x105847A2, 0xA0118BF7, 0xC256B959),
];

impl IRemapParamIDTrait for Controller {
    unsafe fn getCompatibleParamID(
        &self,
        uid: *const TUID,
        old: ParamID,
        out: *mut ParamID,
    ) -> tresult {
        if uid.is_null() || out.is_null() {
            return kInvalidArgument;
        }
        let uid = uid.read_unaligned();
        let Some(i) = PREVIOUS.iter().position(|value| *value == uid) else {
            return kResultFalse;
        };
        // Program values need range conversion and migrate in the state codec.
        // IRemapParamID alone cannot translate an automation lane's values.
        if old == 0 {
            return kResultFalse;
        }
        let Some(id) = LEGACY[i].ids.get(old as usize) else {
            return kResultFalse;
        };
        out.write_unaligned(*id as u32);
        kResultOk
    }
}

struct Handshake(CString);
impl Class for Handshake {
    type Interfaces = (IMessage,);
}
impl IMessageTrait for Handshake {
    unsafe fn getMessageID(&self) -> FIDString {
        self.0.as_ptr()
    }
    unsafe fn setMessageID(&self, _: FIDString) {}
    unsafe fn getAttributes(&self) -> *mut IAttributeList {
        ptr::null_mut()
    }
}
impl IConnectionPointTrait for Processor {
    unsafe fn connect(&self, other: *mut IConnectionPoint) -> tresult {
        let Some(other) = ComRef::from_raw(other) else {
            return kInvalidArgument;
        };
        let token = CString::new(format!(
            "NoctaveOrchestra/{}/{}",
            std::process::id(),
            self.link.key
        ))
        .unwrap();
        let msg = ComWrapper::new(Handshake(token));
        if let Some(m) = msg.to_com_ptr::<IMessage>() {
            other.notify(m.as_ptr());
        }
        kResultOk
    }
    unsafe fn disconnect(&self, _: *mut IConnectionPoint) -> tresult {
        self.link.stop();
        kResultOk
    }
    unsafe fn notify(&self, _: *mut IMessage) -> tresult {
        kResultFalse
    }
}
impl IConnectionPointTrait for Controller {
    unsafe fn connect(&self, other: *mut IConnectionPoint) -> tresult {
        if other.is_null() {
            return kInvalidArgument;
        }
        kResultOk
    }
    unsafe fn disconnect(&self, _: *mut IConnectionPoint) -> tresult {
        self.0.stop_audition();
        *self.0.link.borrow_mut() = Weak::default();
        kResultOk
    }
    unsafe fn notify(&self, msg: *mut IMessage) -> tresult {
        let Some(msg) = ComRef::from_raw(msg) else {
            return kInvalidArgument;
        };
        let name = msg.getMessageID();
        if name.is_null() {
            return kInvalidArgument;
        }
        let Ok(s) = CStr::from_ptr(name).to_str() else {
            return kResultFalse;
        };
        let Some(id) = s
            .strip_prefix(&format!("NoctaveOrchestra/{}/", std::process::id()))
            .and_then(|s| s.parse::<u64>().ok())
        else {
            return kResultFalse;
        };
        let Some(link) = Monitor::lookup(id) else {
            return kResultFalse;
        };
        // A host may replace its component before disconnecting the old peer.
        // Never leave a held preview on the previous audio processor.
        if !self.0.link.borrow().ptr_eq(&link) {
            self.0.stop_audition();
            *self.0.link.borrow_mut() = link;
        }
        kResultOk
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remaps_only_supported_parameter_ids() {
        let wrapper = ComWrapper::new(Controller(Rc::new(EditorState::new())));
        let remap = wrapper.to_com_ptr::<IRemapParamID>().unwrap();
        let mut out = u32::MAX;
        unsafe {
            for (i, uid) in PREVIOUS.iter().enumerate() {
                assert_eq!(remap.getCompatibleParamID(uid, 0, &mut out), kResultFalse);
                for (old, id) in LEGACY[i].ids.iter().enumerate().skip(1) {
                    assert_eq!(
                        remap.getCompatibleParamID(uid, old as u32, &mut out),
                        kResultOk
                    );
                    assert_eq!(out, *id as u32);
                }
                assert_eq!(
                    remap.getCompatibleParamID(uid, u32::MAX, &mut out),
                    kResultFalse
                );
            }
            assert_eq!(
                remap.getCompatibleParamID(&PROCESSOR_ID, 1, &mut out),
                kResultFalse
            );
            assert_eq!(
                remap.getCompatibleParamID(ptr::null(), 1, &mut out),
                kInvalidArgument
            );
        }
    }

    #[test]
    #[ignore = "requires prepared recordings"]
    fn editor_pairing_is_exclusive_and_preview_cannot_be_exported() {
        let state = Rc::new(EditorState::new());
        let controller = ComWrapper::new(Controller(state.clone()))
            .to_com_ptr::<IConnectionPoint>()
            .unwrap();
        let a = Processor::new(crate::tests::library());
        let b = Processor::new(crate::tests::library());
        let first = a.link.clone();
        let second = b.link.clone();
        unsafe {
            assert_eq!(a.connect(controller.as_ptr()), kResultOk);
            let link = state.link.borrow().upgrade().unwrap();
            assert!(Arc::ptr_eq(&link, &first));
            link.preview(62, 100);
            assert!(second.command().is_none());
            let mut engine = a.engine.lock().unwrap();
            engine.preview_block(false);
            assert_eq!(link.active(), [1 << 62, 0]);
            assert!((0..6000).any(|_| engine.sample()[0].abs() > 0.001));
            engine.preview_block(true);
            assert_eq!(link.active(), [0, 0]);
            assert!(link.command().is_none());
            assert!((0..6000).all(|_| engine.sample() == [0., 0.]));
            link.preview(63, 75);
            assert_eq!(b.connect(controller.as_ptr()), kResultOk);
            assert!(first.command().is_none());
            assert!(Arc::ptr_eq(
                &state.link.borrow().upgrade().unwrap(),
                &second
            ));
            second.preview(64, 100);
            let peer = ComWrapper::new(b).to_com_ptr::<IConnectionPoint>().unwrap();
            assert_eq!(controller.disconnect(peer.as_ptr()), kResultOk);
            assert!(second.command().is_none());
            assert!(state.link.borrow().upgrade().is_none());
        }
    }
}
