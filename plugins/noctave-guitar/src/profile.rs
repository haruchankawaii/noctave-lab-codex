use vst3::{Steinberg::TUID, uid};

use crate::patch::P;
pub(crate) type Engine = crate::engine::Guitar;

pub(crate) const NAME: &str = "Noctave Guitar";
pub(crate) const BANK_RESOURCE: &str = "Electric Guitar.pcm";
pub(crate) const SUBCATEGORY: &str = "Instrument|Guitar";
pub(crate) const PROCESSOR_ID: TUID = uid(0x63E45953, 0x926F4334, 0x9D24161A, 0xD07EBBB9);
pub(crate) const CONTROLLER_ID: TUID = uid(0x823F195B, 0x2C20441F, 0xA3C4B3FA, 0x003C9E63);
pub(crate) const STATE_MAGIC: &[u8; 8] = b"NCTGST01";
pub(crate) const STATE_VERSION: u8 = 1;
pub(crate) const STATE_EXTRAS: &[P] = &[];
pub(crate) const TAIL_SECONDS: f32 = 8.0;

pub(crate) fn state_version(header: &[u8]) -> Option<u8> {
    (header == STATE_MAGIC).then_some(1)
}
pub(crate) fn migrate_parameter(_version: u8, _id: usize, value: f32) -> f32 {
    value
}
pub(crate) fn process_mode(_engine: &mut Engine, _offline: bool) {}

pub(crate) fn controller_parameter(cc: i16) -> Option<P> {
    match cc {
        1 => Some(P::Wheel),
        129 => Some(P::Bend),
        _ => None,
    }
}

#[cfg(windows)]
mod editor {
    use crate::{
        patch::{P, PARAMS},
        view::{Field, field},
    };

    pub(crate) const EDITOR_CLASS: &str = "NoctaveGuitarEditor";
    pub(crate) const EDITOR_SUBTITLE: &str = "Sampled Electric Guitar";
    pub(crate) const EDITOR_GROUPS: [&str; 3] =
        ["Performance", "Pickup & Amp", "Stereo & Ambience"];

    pub(crate) fn choices(parameter: P) -> &'static [&'static str] {
        PARAMS[parameter as usize].choices
    }

    pub(crate) const FIELDS: [Field; 13] = [
        field(P::Output, "Output", 654, 10, 111),
        field(P::Mode, "Articulation", 271, 169, 112),
        field(P::Tuning, "Tuning", 394, 169, 112),
        field(P::Position, "Fret Position", 517, 169, 112),
        field(P::Strum, "Strum (± ms)", 640, 169, 112),
        field(P::Pickup, "Pickup / Tracking", 271, 293, 112),
        field(P::Amp, "Amp", 394, 293, 112),
        field(P::Drive, "Drive", 517, 293, 112),
        field(P::Tone, "Tone", 640, 293, 112),
        field(P::Width, "Stereo Width", 271, 417, 112),
        field(P::Delay, "Echo", 394, 417, 112),
        field(P::Space, "Space", 517, 417, 112),
        field(P::Release, "Release", 640, 417, 112),
    ];
}

#[cfg(windows)]
pub(crate) use editor::*;
