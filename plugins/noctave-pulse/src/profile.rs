use vst3::{Steinberg::TUID, uid};

use crate::patch::P;

pub(crate) type Engine = crate::engine::Pulse;
pub(crate) const NAME: &str = "Noctave Pulse";
pub(crate) const BANK_RESOURCE: &str = "Pulse.pcm";
pub(crate) const BANK_MAGIC: &[u8; 8] = b"NCTPLS01";
pub(crate) const BANK_SOURCES: usize = crate::patch::SOURCE_COUNT;
pub(crate) const SUBCATEGORY: &str = "Instrument|Sampler";
pub(crate) const PROCESSOR_ID: TUID = uid(0x1E0D9241, 0x105847A2, 0xA0118BF7, 0xC256B959);
pub(crate) const CONTROLLER_ID: TUID = uid(0x4B5C4A91, 0x956941F6, 0xAE05B15A, 0x0513C98E);
pub(crate) const STATE_MAGIC: &[u8; 8] = b"NCPULS01";
pub(crate) const STATE_VERSION: u8 = 1;
pub(crate) const STATE_EXTRAS: &[(u8, P)] = &[];
pub(crate) const TAIL_SECONDS: f32 = 20.0;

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

    pub(crate) const EDITOR_CLASS: &str = "NoctavePulseEditor";
    pub(crate) const EDITOR_SUBTITLE: &str = "Drum rack    /    Chromatic 808 on MIDI 24-35";
    pub(crate) const EDITOR_GROUPS: [&str; 3] = ["Drum pads    /    Click to audition", "", "Mix"];
    pub(crate) fn choices(parameter: P) -> &'static [&'static str] {
        PARAMS[parameter as usize].choices
    }
    pub(crate) const FIELDS: [Field; 30] = [
        field(P::Tone, "Tone", 375, 10, 85),
        field(P::Drive, "Drive", 472, 10, 85),
        field(P::Room, "Room", 569, 10, 85),
        field(P::Output, "Output", 666, 10, 90),
        field(P::Kick, "Kick", 271, 396, 87),
        field(P::Snare, "Snare / Clap", 368, 396, 90),
        field(P::Hats, "Hats", 468, 396, 88),
        field(P::Perc, "Perc / FX", 566, 396, 88),
        field(P::Sub, "Sub", 664, 396, 92),
        field(P::Tune, "Drum tune", 271, 448, 87),
        field(P::Length, "Decay", 368, 448, 90),
        field(P::Velocity, "Velocity", 468, 448, 88),
        field(P::Width, "Width", 566, 448, 88),
        field(P::Human, "Humanize", 664, 448, 92),
        crate::view::pad(P::Hit, "Kick", 0),
        crate::view::pad(P::Hit, "Rim", 1),
        crate::view::pad(P::Hit, "Snare", 2),
        crate::view::pad(P::Hit, "Clap", 3),
        crate::view::pad(P::Hit, "Ghost", 4),
        crate::view::pad(P::Hit, "Low tom", 5),
        crate::view::pad(P::Hit, "Closed hat", 6),
        crate::view::pad(P::Hit, "Mid tom", 7),
        crate::view::pad(P::Hit, "Snap", 8),
        crate::view::pad(P::Hit, "High tom", 9),
        crate::view::pad(P::Hit, "Open hat", 10),
        crate::view::pad(P::Hit, "Shaker", 11),
        crate::view::pad(P::Hit, "Roll", 12),
        crate::view::pad(P::Hit, "Crash", 13),
        crate::view::pad(P::Hit, "Accent", 14),
        crate::view::pad(P::Hit, "Ride", 15),
    ];
}
#[cfg(windows)]
pub(crate) use editor::*;
