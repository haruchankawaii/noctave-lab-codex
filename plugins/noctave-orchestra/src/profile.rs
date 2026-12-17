pub(crate) use crate::contract::NAME;
pub(crate) use crate::engine::Engine;
use crate::patch::P;
use vst3::{Steinberg::TUID, uid};
pub(crate) const BANK_RESOURCE: &str = "Gallery.pcm";
pub(crate) const SUBCATEGORY: &str = "Instrument|Sampler";
pub(crate) const PROCESSOR_ID: TUID = uid(0x2548C889, 0xC14349DA, 0x989F19F8, 0x0CDE2A45);
pub(crate) const CONTROLLER_ID: TUID = uid(0xB5F61877, 0xC15C4478, 0xAAF196CF, 0x30F92C30);
pub(crate) const TAIL_SECONDS: f32 = 35.0;
pub(crate) const STATE_EXTRAS: &[(u8, P)] = &[];

pub(crate) fn controller_parameter(cc: i16) -> Option<P> {
    match cc {
        1 => Some(P::Wheel),
        11 => Some(P::Expression),
        64 => Some(P::Pedal),
        129 => Some(P::Bend),
        _ => None,
    }
}
pub(crate) fn process_mode(engine: &mut Engine, offline: bool) {
    engine.preview_block(offline);
}
