use vst3::{Steinberg::TUID, uid};

use crate::patch::P;

pub(crate) type Engine = crate::engine::Winds;
pub(crate) const NAME: &str = "Noctave Winds";
pub(crate) const BANK_RESOURCE: &str = "Winds.pcm";
pub(crate) const BANK_MAGIC: &[u8; 8] = b"NCTWND01";
pub(crate) const BANK_SOURCES: usize = crate::patch::SOURCE_COUNT;
pub(crate) const SUBCATEGORY: &str = "Instrument|Sampler";
pub(crate) const PROCESSOR_ID: TUID = uid(0xAEFBA40F, 0x8AF945B1, 0x8F3FC817, 0x9677EFC8);
pub(crate) const CONTROLLER_ID: TUID = uid(0x06EE222C, 0x63FB4223, 0xA3C3C593, 0x0741B9CE);
pub(crate) const STATE_MAGIC: &[u8; 8] = b"NCWIND01";
pub(crate) const STATE_VERSION: u8 = 1;
pub(crate) const STATE_EXTRAS: &[(u8, P)] = &[];
pub(crate) const TAIL_SECONDS: f32 = 28.0;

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
        11 => Some(P::Expression),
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

    pub(crate) const EDITOR_CLASS: &str = "NoctaveWindsEditor";
    pub(crate) const EDITOR_SUBTITLE: &str = "Woodwinds & Brass · MIDI 12–18";
    pub(crate) const EDITOR_GROUPS: [&str; 3] = [
        "Instruments & Articulation",
        "Performance",
        "Space & Sustain",
    ];

    pub(crate) fn choices(parameter: P) -> &'static [&'static str] {
        PARAMS[parameter as usize].choices
    }

    pub(crate) const FIELDS: [Field; 18] = [
        field(P::Blend, "Layer B Mix", 271, 10, 91),
        field(P::Interval, "Layer B Pitch", 369, 10, 91),
        field(P::Tone, "Tone", 467, 10, 91),
        field(P::Width, "Stereo Width", 565, 10, 91),
        field(P::Output, "Output", 663, 10, 91),
        field(P::InstrumentA, "Instrument A", 271, 169, 153),
        field(P::InstrumentB, "Instrument B", 436, 169, 153),
        field(P::Articulation, "Articulation", 601, 169, 153),
        field(P::Mode, "Playing Mode", 271, 293, 91),
        field(P::Breath, "Breath", 369, 293, 91),
        field(P::Vibrato, "Vibrato Depth", 467, 293, 91),
        field(P::Attack, "Attack", 565, 293, 91),
        field(P::Release, "Release", 663, 293, 91),
        field(P::Hold, "Sustain Hold", 271, 417, 91),
        field(P::Room, "Reverb Mix", 369, 417, 91),
        field(P::Decay, "Reverb Time", 467, 417, 91),
        field(P::Echo, "Echo Mix", 565, 417, 91),
        field(P::Time, "Echo Time", 663, 417, 91),
    ];
}

#[cfg(windows)]
pub(crate) use editor::*;
