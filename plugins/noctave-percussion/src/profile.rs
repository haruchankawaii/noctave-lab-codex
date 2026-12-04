use vst3::{Steinberg::TUID, uid};

use crate::patch::P;

pub(crate) type Engine = crate::engine::Percussion;
pub(crate) const NAME: &str = "Noctave Cinematic Percussion";
pub(crate) const BANK_RESOURCE: &str = "CinematicPercussion.pcm";
pub(crate) const BANK_MAGIC: &[u8; 8] = b"NCTPRC01";
pub(crate) const BANK_SOURCES: usize = crate::patch::SOURCE_COUNT;
pub(crate) const SUBCATEGORY: &str = "Instrument|Sampler";
pub(crate) const PROCESSOR_ID: TUID = uid(0xBDCB8398, 0x105847A2, 0xA0118BF7, 0xC256B959);
pub(crate) const CONTROLLER_ID: TUID = uid(0xA929A4E2, 0x956941F6, 0xAE05B15A, 0x0513C98E);
pub(crate) const STATE_MAGIC: &[u8; 8] = b"NCPERC01";
pub(crate) const STATE_VERSION: u8 = 1;
pub(crate) const STATE_EXTRAS: &[(u8, P)] = &[];
pub(crate) const TAIL_SECONDS: f32 = 34.0;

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

    pub(crate) const EDITOR_CLASS: &str = "NoctavePercussionEditor";
    pub(crate) const EDITOR_SUBTITLE: &str = "Orchestral percussion · Switches MIDI 12–18";
    pub(crate) const EDITOR_GROUPS: [&str; 3] =
        ["Keyboard & Sources", "Performance", "Envelope & Space"];

    pub(crate) fn choices(parameter: P) -> &'static [&'static str] {
        PARAMS[parameter as usize].choices
    }

    pub(crate) const FIELDS: [Field; 18] = [
        field(P::Tone, "Tone", 399, 10, 109),
        field(P::Width, "Stereo Width", 522, 10, 109),
        field(P::Output, "Output", 645, 10, 111),
        field(P::Layout, "Key Layout", 271, 169, 111),
        field(P::SoundA, "Solo Sound A", 391, 169, 129),
        field(P::SoundB, "Layer Sound B", 529, 169, 122),
        field(P::Articulation, "Articulation", 660, 169, 96),
        field(P::Blend, "Layer B Mix", 271, 293, 91),
        field(P::Interval, "Layer B Pitch", 369, 293, 91),
        field(P::Tune, "Tuning", 467, 293, 91),
        field(P::Velocity, "Velocity", 565, 293, 91),
        field(P::Tail, "Tail Mode", 663, 293, 93),
        field(P::Attack, "Attack", 271, 417, 74),
        field(P::Release, "Release", 352, 417, 74),
        field(P::Damping, "Damping", 433, 417, 74),
        field(P::Rate, "Repeat Rate", 514, 417, 74),
        field(P::Rise, "Swell Time", 595, 417, 74),
        field(P::Room, "Reverb Mix", 676, 417, 80),
    ];
}

#[cfg(windows)]
pub(crate) use editor::*;
