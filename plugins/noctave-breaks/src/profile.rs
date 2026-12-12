use vst3::{Steinberg::TUID, uid};

use crate::patch::P;

pub(crate) type Engine = crate::engine::Breaks;
pub(crate) const NAME: &str = "Noctave Breaks";
pub(crate) const BANK_RESOURCE: &str = "Breaks.pcm";
pub(crate) const BANK_MAGIC: &[u8; 8] = b"NCTBRK01";
pub(crate) const BANK_SOURCES: usize = crate::patch::PRESETS.len() + 1;
pub(crate) const SUBCATEGORY: &str = "Instrument|Sampler";
pub(crate) const PROCESSOR_ID: TUID = uid(0xB325715B, 0xA3B74DA7, 0x981D2859, 0x85BD987D);
pub(crate) const CONTROLLER_ID: TUID = uid(0x5A42D919, 0x85DC4C91, 0xB279D401, 0xC0690BB4);
pub(crate) const STATE_MAGIC: &[u8; 8] = b"NCBREAK1";
pub(crate) const STATE_VERSION: u8 = 1;
pub(crate) const STATE_EXTRAS: &[(u8, P)] = &[];
pub(crate) const TAIL_SECONDS: f32 = 16.0;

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

    pub(crate) const EDITOR_CLASS: &str = "NoctaveBreaksEditor";
    pub(crate) const EDITOR_SUBTITLE: &str = "Hold MIDI 60 for loop   /   61-65 for remixes";
    pub(crate) const EDITOR_GROUPS: [&str; 3] = [
        "Slices    /    Click a pad or play MIDI 36 - 51",
        "",
        "Playback   /   MIDI 24 - 27 starts at bar",
    ];

    pub(crate) fn choices(parameter: P) -> &'static [&'static str] {
        PARAMS[parameter as usize].choices
    }

    use crate::patch::CAPTIONS;
    pub(crate) const FIELDS: [Field; 30] = [
        crate::view::loop_pad(P::Hit),
        field(P::Tone, "Tone", 394, 10, 112),
        field(P::Drive, "Drive", 518, 10, 112),
        field(P::Output, "Output", 642, 10, 112),
        field(P::Clock, "Clock", 266, 396, 93),
        field(P::Speed, "Speed", 365, 396, 93),
        field(P::Order, "Order", 464, 396, 93),
        field(P::Bar, "Start bar", 563, 396, 93),
        field(P::Gate, "Gate", 662, 396, 93),
        field(P::Tune, "Tune", 266, 448, 93),
        field(P::Swing, "Swing", 365, 448, 93),
        field(P::Repeat, "Repeat", 464, 448, 93),
        field(P::Room, "Room", 563, 448, 93),
        field(P::Width, "Width", 662, 448, 93),
        crate::view::pad(P::Hit, "1.1", 0, &CAPTIONS, &[]),
        crate::view::pad(P::Hit, "1.2", 1, &CAPTIONS, &[]),
        crate::view::pad(P::Hit, "1.3", 2, &CAPTIONS, &[]),
        crate::view::pad(P::Hit, "1.4", 3, &CAPTIONS, &[]),
        crate::view::pad(P::Hit, "2.1", 4, &CAPTIONS, &[]),
        crate::view::pad(P::Hit, "2.2", 5, &CAPTIONS, &[]),
        crate::view::pad(P::Hit, "2.3", 6, &CAPTIONS, &[]),
        crate::view::pad(P::Hit, "2.4", 7, &CAPTIONS, &[]),
        crate::view::pad(P::Hit, "3.1", 8, &CAPTIONS, &[]),
        crate::view::pad(P::Hit, "3.2", 9, &CAPTIONS, &[]),
        crate::view::pad(P::Hit, "3.3", 10, &CAPTIONS, &[]),
        crate::view::pad(P::Hit, "3.4", 11, &CAPTIONS, &[]),
        crate::view::pad(P::Hit, "4.1", 12, &CAPTIONS, &[]),
        crate::view::pad(P::Hit, "4.2", 13, &CAPTIONS, &[]),
        crate::view::pad(P::Hit, "4.3", 14, &CAPTIONS, &[]),
        crate::view::pad(P::Hit, "4.4", 15, &CAPTIONS, &[]),
    ];
}

#[cfg(windows)]
pub(crate) use editor::*;
