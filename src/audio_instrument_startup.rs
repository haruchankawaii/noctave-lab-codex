//! Initial VST construction and preset loading must not spend playback headroom.
use super::{BLOCK, PluginDescriptor, PluginInstrument};
use crate::model::PluginRef;
use crossbeam_channel::{Receiver, TryRecvError, bounded};
use std::path::PathBuf;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use uuid::Uuid;

#[derive(Clone)]
pub(super) struct StartupRequest {
    pub project_id: Uuid,
    pub track_id: Uuid,
    pub epoch: Uuid,
    pub reference: PluginRef,
    pub descriptor_path: PathBuf,
    pub rate: u32,
    pub time_signature: [u8; 2],
}

impl StartupRequest {
    pub fn matches(
        &self,
        project_id: Uuid,
        track_id: Uuid,
        reference: &PluginRef,
        rate: u32,
        time_signature: [u8; 2],
    ) -> bool {
        self.project_id == project_id
            && self.track_id == track_id
            && self.rate == rate
            && self.time_signature == time_signature
            && self.reference.path == reference.path
            && self.reference.class_id == reference.class_id
            && self.reference.state == reference.state
            && self.reference.parameters == reference.parameters
    }
}

pub(super) struct LoadedInstrument {
    pub plugin: PluginInstrument,
    pub base_state: Vec<u8>,
}

pub(super) type InstrumentLoader =
    Arc<dyn Fn(&StartupRequest, &AtomicBool) -> Result<LoadedInstrument, String> + Send + Sync>;

#[cfg(test)]
thread_local! {
    static TEST_LOADER: std::cell::RefCell<Option<InstrumentLoader>> = const { std::cell::RefCell::new(None) };
}
#[cfg(test)]
pub(super) fn test_loader() -> Option<InstrumentLoader> {
    TEST_LOADER.with(|loader| loader.borrow().clone())
}
#[cfg(test)]
pub(super) fn set_test_loader(loader: InstrumentLoader) {
    TEST_LOADER.with(|current| *current.borrow_mut() = Some(loader));
}

pub(super) struct PendingInstrument {
    pub request: StartupRequest,
    cancel: Arc<AtomicBool>,
    result: Receiver<(Uuid, Result<LoadedInstrument, String>)>,
}

impl PendingInstrument {
    pub fn spawn(
        request: StartupRequest,
        loader: Option<InstrumentLoader>,
    ) -> Result<Self, String> {
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = cancel.clone();
        let worker_request = request.clone();
        let (completed, result) = bounded(1);
        std::thread::Builder::new()
            .name(format!("VST load: {}", request.reference.name))
            .spawn(move || {
                let result = match loader {
                    Some(loader) => loader(&worker_request, &worker_cancel),
                    None => load(&worker_request, &worker_cancel),
                };
                // A superseded/deleted slot must release its native result here,
                // without crossing back onto the audio deadline.
                if !worker_cancel.load(Ordering::Acquire) {
                    let _ = completed.send((worker_request.epoch, result));
                }
            })
            .map_err(|error| format!("Cannot start instrument loader: {error}"))?;
        Ok(Self {
            request,
            cancel,
            result,
        })
    }

    pub fn poll(&self) -> Option<Result<LoadedInstrument, String>> {
        match self.result.try_recv() {
            Ok((epoch, result)) if epoch == self.request.epoch => Some(result),
            Ok(_) => Some(Err("Instrument startup identity changed".into())),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                Some(Err("Instrument loader stopped before completing".into()))
            }
        }
    }
}

impl Drop for PendingInstrument {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}

fn check_cancel(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Acquire) {
        Err("Instrument startup cancelled".into())
    } else {
        Ok(())
    }
}

fn load(request: &StartupRequest, cancel: &AtomicBool) -> Result<LoadedInstrument, String> {
    check_cancel(cancel)?;
    let descriptor = PluginDescriptor {
        path: request.descriptor_path.clone(),
        class_id: request.reference.class_id.clone(),
        name: request.reference.name.clone(),
        vendor: String::new(),
        category: "Instrument".into(),
    };
    let mut plugin = PluginInstrument::load(&descriptor, f64::from(request.rate), BLOCK)?;
    check_cancel(cancel)?;
    let base_state = plugin.save_state()?;
    check_cancel(cancel)?;
    if !request.reference.state.is_empty() {
        plugin.load_state(&request.reference.state)?;
    }
    check_cancel(cancel)?;
    for (&id, &value) in &request.reference.parameters {
        plugin.set_parameter(id, value)?;
        check_cancel(cancel)?;
    }
    plugin.set_time_signature(
        request.time_signature[0] as i32,
        request.time_signature[1] as i32,
    )?;
    check_cancel(cancel)?;
    Ok(LoadedInstrument { plugin, base_state })
}
