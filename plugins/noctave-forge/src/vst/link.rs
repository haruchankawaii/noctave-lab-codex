//! A main-thread IConnectionPoint handshake pairs a processor and its
//! controller. A host may interpose its own connection proxies. The token
//! only resolves in this module and contains no address. No cross-instance
//! fallback is attempted if a host isolates the two halves.
use super::*;
use std::ffi::CString;
pub(super) struct Link {
    pub engine: Mutex<Engine>,
    pub rate: AtomicU32,
    pub latency: AtomicUsize,
    pub monitor: Arc<Monitor>,
    pub mono_input: std::sync::atomic::AtomicBool,
    pub mono_output: std::sync::atomic::AtomicBool,
    preview: Mutex<Option<Box<Preview>>>,
    capture_latency: AtomicUsize,
    key: u64,
}
struct Preview {
    rig: Engine,
    cursor: usize,
    take: usize,
    tail: usize,
    rate: f32,
}
fn links() -> &'static Mutex<HashMap<u64, Weak<Link>>> {
    static MAP: OnceLock<Mutex<HashMap<u64, Weak<Link>>>> = OnceLock::new();
    MAP.get_or_init(Default::default)
}
impl Link {
    pub(super) fn new() -> Arc<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let key = NEXT.fetch_add(1, Ordering::Relaxed);
        let monitor = Arc::new(Monitor::default());
        let mut engine = Engine::new(48000.);
        engine.monitor(monitor.clone());
        let link = Arc::new(Self {
            engine: Mutex::new(engine),
            monitor,
            key,
            mono_input: Default::default(),
            mono_output: Default::default(),
            rate: AtomicU32::new(48000f32.to_bits()),
            latency: AtomicUsize::new(0),
            preview: Mutex::new(None),
            capture_latency: AtomicUsize::new(0),
        });
        links()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key, Arc::downgrade(&link));
        link
    }
    pub(super) fn install(&self, files: &Assets) -> bool {
        let rate = f32::from_bits(self.rate.load(Ordering::Acquire));
        let Ok(next) = crate::dsp::Prepared::new(rate, files) else {
            return false;
        };
        // Parse, allocate and retire long buffers outside the swap.
        let old = {
            let Ok(mut e) = self.engine.lock() else {
                return false;
            };
            if rate.to_bits() != self.rate.load(Ordering::Relaxed) {
                return false;
            }
            let prev = e.replace(next);
            self.sync_latency(&e);
            prev
        };
        drop(old);
        self.stop_preview();
        true
    }
    pub(super) fn sync_latency(&self, engine: &Engine) {
        self.capture_latency
            .store(engine.capture_latency(), Ordering::Release);
        self.latency
            .store(engine.latency_frames(), Ordering::Release);
    }
    pub(super) fn predict_latency(&self, patch: Patch) {
        let value = if patch.ix(NAM) > 0 && patch.ix(14) == 0 {
            self.capture_latency.load(Ordering::Acquire)
        } else {
            0
        };
        self.latency.store(value, Ordering::Release);
    }
    pub(super) fn stop_preview(&self) {
        self.monitor.audition.store(0, Ordering::Release);
    }
    // The editor prepares a completely separate amp, including its IR
    // history, gates and reverb. Audio never allocates or drops this rig.
    pub(super) fn prepare_preview(&self, p: Patch, files: &Assets) {
        let request = self.monitor.audition.load(Ordering::Acquire);
        if request == 0 {
            if let Ok(mut old) = self.preview.try_lock() {
                old.take();
            }
            return;
        }
        if !(257..=256 + crate::TAKES.len() as u32).contains(&request) {
            return;
        }
        let take = (request - 257) as usize;
        let rate = f32::from_bits(self.rate.load(Ordering::Acquire));
        let mut rig = Engine::new(rate);
        if rig.set_assets(files).is_err() {
            self.stop_preview();
            return;
        }
        rig.set_patch(p);
        rig.reset();
        rig.monitor(self.monitor.clone());
        let tail = (crate::files::di_pcm(take).len() as f32 * rate / 96000.) as usize
            + rate as usize * 3 / 4;
        if let Ok(mut slot) = self.preview.lock() {
            *slot = Some(Box::new(Preview {
                rig,
                cursor: 0,
                take,
                tail,
                rate,
            }));
            let _ = self.monitor.audition.compare_exchange(
                request,
                request - 256,
                Ordering::AcqRel,
                Ordering::Acquire,
            );
        }
    }
    pub(super) fn render_preview(
        &self,
        frames: &mut [[f32; 2]],
        r: f32,
        p: Patch,
        tempo: f32,
    ) -> bool {
        let request = self.monitor.audition.load(Ordering::Acquire);
        if !(1..=crate::TAKES.len() as u32).contains(&request) {
            return false;
        }
        let Ok(mut guard) = self.preview.try_lock() else {
            return false;
        };
        let Some(preview) = guard.as_mut() else {
            return false;
        };
        if preview.take + 1 != request as usize || preview.rate != r {
            return false;
        }
        preview.rig.set_patch(p);
        preview.rig.transport(tempo, (4, 4));
        for (j, dst) in frames.iter_mut().enumerate() {
            let v = crate::files::di_sample(preview.take, (preview.cursor + j) as f32 * 48000. / r)
                .unwrap_or(0.);
            *dst = [v; 2];
        }
        preview.rig.process(frames);
        for dst in frames {
            let gain = (preview.tail.saturating_sub(preview.cursor) as f32 * 7. / r).min(1.);
            *dst = dst.map(|v| v * gain);
            preview.cursor += 1;
        }
        if preview.cursor >= preview.tail {
            let _ = self.monitor.audition.compare_exchange(
                request,
                0,
                Ordering::AcqRel,
                Ordering::Relaxed,
            );
        }
        true
    }
}
impl Drop for Link {
    fn drop(&mut self) {
        if let Ok(mut m) = links().lock() {
            m.remove(&self.key);
        }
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
        let token =
            CString::new(format!("NoctaveForge/{}/{}", std::process::id(), self.key)).unwrap();
        let msg = ComWrapper::new(Handshake(token));
        if let Some(m) = msg.to_com_ptr::<IMessage>() {
            other.notify(m.as_ptr());
        }
        kResultOk
    }
    unsafe fn disconnect(&self, _: *mut IConnectionPoint) -> tresult {
        self.stop_preview();
        kResultOk
    }
    unsafe fn notify(&self, _: *mut IMessage) -> tresult {
        kResultFalse
    }
}
impl IConnectionPointTrait for Controller {
    unsafe fn connect(&self, _: *mut IConnectionPoint) -> tresult {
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
            .strip_prefix(&format!("NoctaveForge/{}/", std::process::id()))
            .and_then(|s| s.parse::<u64>().ok())
        else {
            return kResultFalse;
        };
        let Some(link) = links().lock().ok().and_then(|m| m.get(&id).cloned()) else {
            return kResultFalse;
        };
        *self.0.link.borrow_mut() = link;
        kResultOk
    }
}
impl EditorState {
    pub(crate) fn monitor(&self) -> Option<Arc<Monitor>> {
        self.link.borrow().upgrade().map(|l| l.monitor.clone())
    }
    pub(crate) fn stop_audition(&self) {
        if let Some(l) = self.link.borrow().upgrade() {
            l.stop_preview();
            l.prepare_preview(self.patch.get(), &self.files.borrow());
        }
    }
    pub(crate) fn service_audition(&self) {
        if let Some(l) = self.link.borrow().upgrade() {
            l.prepare_preview(self.patch.get(), &self.files.borrow())
        }
    }
    pub(crate) fn commit_files(&self, files: Assets) -> bool {
        if self.files.borrow().eq(&files) {
            return true;
        }
        let Some(l) = self.link.borrow().upgrade() else {
            return false;
        };
        let remapped = self.files.borrow().midi != files.midi;
        let only_map = remapped
            && self.files.borrow().ir == files.ir
            && self.files.borrow().capture == files.capture;
        if only_map {
            let Ok(mut e) = l.engine.lock() else {
                return false;
            };
            if e.set_assets(&files).is_err() {
                return false;
            }
        } else if !l.install(&files) {
            return false;
        }
        *self.files.borrow_mut() = files;
        let handler = self.handler.borrow().clone();
        if let Some(h) = handler {
            unsafe {
                if let Some(dirty) = h.cast::<IComponentHandler2>() {
                    dirty.setDirty(1);
                }
                let mut flags = RestartFlags_::kParamValuesChanged;
                if remapped {
                    flags |= RestartFlags_::kMidiCCAssignmentChanged;
                }
                if !only_map {
                    flags |= RestartFlags_::kLatencyChanged;
                }
                h.restartComponent(flags);
            }
        }
        true
    }
}
