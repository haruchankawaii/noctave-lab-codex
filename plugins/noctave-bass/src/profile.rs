use vst3::{Steinberg::TUID, uid};

use crate::patch::P;
pub(crate) type Engine = crate::engine::Bass;

pub(crate) const NAME: &str = "Noctave Bass";
pub(crate) const BANK_RESOURCE: &str = "Electric Bass.pcm";
pub(crate) const SUBCATEGORY: &str = "Instrument|Bass";
pub(crate) const PROCESSOR_ID: TUID = uid(0xEA5D72B3, 0xCB694F91, 0x8A6ECF3B, 0xA5D70846);
pub(crate) const CONTROLLER_ID: TUID = uid(0x6C28AC39, 0x81F2476A, 0x97D013B5, 0x8874A2E5);
pub(crate) const STATE_MAGIC: &[u8; 8] = b"NCTBST01";
pub(crate) const STATE_VERSION: u8 = 1;
pub(crate) const STATE_EXTRAS: &[(u8, P)] = &[];
pub(crate) const TAIL_SECONDS: f32 = 10.25;

pub(crate) fn state_version(header: &[u8]) -> Option<u8> {
    (header == STATE_MAGIC).then_some(STATE_VERSION)
}

pub(crate) fn migrate_parameter(_version: u8, _id: usize, value: f32) -> f32 {
    value
}

pub(crate) fn process_mode(_engine: &mut Engine, _offline: bool) {}

pub(crate) fn controller_parameter(cc: i16) -> Option<P> {
    match cc {
        1 => Some(P::Wheel),
        64 => Some(P::Pedal),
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

    pub(crate) const EDITOR_CLASS: &str = "NoctaveBassEditor";
    pub(crate) const EDITOR_SUBTITLE: &str = "Sampled Five-String Electric Bass";
    pub(crate) const EDITOR_GROUPS: [&str; 3] = ["Playing Style", "Dynamics", "Parallel Bass Amp"];

    pub(crate) fn choices(parameter: P) -> &'static [&'static str] {
        PARAMS[parameter as usize].choices
    }

    pub(crate) const FIELDS: [Field; 15] = [
        field(P::Body, "Low Body", 394, 10, 112),
        field(P::Impact, "Sub Impact", 517, 10, 112),
        field(P::Output, "Output", 654, 10, 111),
        field(P::Articulation, "Articulation", 271, 169, 112),
        field(P::Tuning, "Tuning", 394, 169, 112),
        field(P::Legato, "Legato", 517, 169, 112),
        field(P::Hold, "Sustain Hold", 640, 169, 112),
        field(P::Attack, "Attack", 271, 293, 112),
        field(P::Decay, "Decay", 394, 293, 112),
        field(P::Sustain, "Sustain Level", 517, 293, 112),
        field(P::Release, "Release", 640, 293, 112),
        field(P::Amp, "Amp", 271, 417, 112),
        field(P::Drive, "Drive", 394, 417, 112),
        field(P::Blend, "Amp Blend", 517, 417, 112),
        field(P::Tone, "Tone", 640, 417, 112),
    ];
}

#[cfg(windows)]
pub(crate) use editor::*;
