use vst3::{Steinberg::TUID, uid};

use crate::patch::P;

pub(crate) type Engine = crate::engine::Strings;
pub(crate) const NAME: &str = "Noctave Strings";
pub(crate) const BANK_RESOURCE: &str = "Strings.pcm";
pub(crate) const BANK_MAGIC: &[u8; 8] = b"NCTSTR01";
pub(crate) const BANK_SOURCES: usize = crate::patch::SOURCE_COUNT;
pub(crate) const SUBCATEGORY: &str = "Instrument|Sampler";
pub(crate) const PROCESSOR_ID: TUID = uid(0xF79703DA, 0xFC4A47AD, 0xA2B3325E, 0x39FD50F2);
pub(crate) const CONTROLLER_ID: TUID = uid(0xFE0EE73F, 0xA6024393, 0x8F032D63, 0xA162602C);
pub(crate) const STATE_MAGIC: &[u8; 8] = b"NCSTRGS1";
pub(crate) const STATE_VERSION: u8 = 1;
pub(crate) const STATE_EXTRAS: &[(u8, P)] = &[];
pub(crate) const TAIL_SECONDS: f32 = 29.0;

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

    pub(crate) const EDITOR_CLASS: &str = "NoctaveStringsEditor";
    pub(crate) const EDITOR_SUBTITLE: &str = "Sampled Strings · Keys C0–F#0";
    pub(crate) const EDITOR_GROUPS: [&str; 3] =
        ["Section & Articulation", "Performance", "Space & Sustain"];

    pub(crate) fn choices(parameter: P) -> &'static [&'static str] {
        PARAMS[parameter as usize].choices
    }

    pub(crate) const FIELDS: [Field; 16] = [
        field(P::Tone, "Tone", 394, 10, 112),
        field(P::Width, "Stereo Width", 517, 10, 112),
        field(P::Output, "Output", 654, 10, 111),
        field(P::Section, "Section", 271, 169, 112),
        field(P::Articulation, "Articulation", 394, 169, 112),
        field(P::Mode, "Playing Mode", 517, 169, 112),
        field(P::Dynamics, "Bow Dynamics", 640, 169, 112),
        field(P::Attack, "Attack", 271, 293, 112),
        field(P::Release, "Release", 394, 293, 112),
        field(P::Legato, "Legato Time", 517, 293, 112),
        field(P::Vibrato, "Vibrato Depth", 640, 293, 112),
        field(P::Hold, "Sustain Hold", 271, 417, 91),
        field(P::Room, "Reverb Mix", 369, 417, 91),
        field(P::Decay, "Reverb Time", 467, 417, 91),
        field(P::Echo, "Echo Mix", 565, 417, 91),
        field(P::Time, "Echo Time", 663, 417, 91),
    ];
}

#[cfg(windows)]
pub(crate) use editor::*;
