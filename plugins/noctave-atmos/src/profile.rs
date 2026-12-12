use vst3::{Steinberg::TUID, uid};

use crate::patch::P;

pub(crate) type Engine = crate::engine::Atmos;
pub(crate) const NAME: &str = "Noctave Atmos";
pub(crate) const BANK_RESOURCE: &str = "Atmos.pcm";
pub(crate) const BANK_MAGIC: &[u8; 8] = b"NCTATM01";
pub(crate) const BANK_SOURCES: usize = crate::patch::SOUNDS.len();
pub(crate) const SUBCATEGORY: &str = "Instrument|Sampler";
pub(crate) const PROCESSOR_ID: TUID = uid(0xD7B6E238, 0x5DBA493A, 0x9D281A85, 0x2F4B73C0);
pub(crate) const CONTROLLER_ID: TUID = uid(0x896F3AB5, 0xB10C4A62, 0x9CCD5472, 0xBD68A052);
pub(crate) const STATE_MAGIC: &[u8; 8] = b"NCATMOS1";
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
        64 => Some(P::Pedal),
        129 => Some(P::Bend),
        _ => None,
    }
}

#[cfg(windows)]
mod editor {
    use crate::{
        patch::{P, PARAMS},
        view::{Field, field, xy},
    };

    pub(crate) const EDITOR_CLASS: &str = "NoctaveAtmosEditor";
    pub(crate) const EDITOR_SUBTITLE: &str = "Four-layer ambient instrument";
    pub(crate) const EDITOR_GROUPS: [&str; 3] = ["Sample Layers", "Performance", "Space & Motion"];

    pub(crate) fn choices(parameter: P) -> &'static [&'static str] {
        PARAMS[parameter as usize].choices
    }

    pub(crate) const FIELDS: [Field; 28] = [
        xy(P::X, P::Y),
        field(P::Tone, "Tone", 394, 10, 112),
        field(P::Width, "Width", 518, 10, 112),
        field(P::Output, "Output", 642, 10, 112),
        field(P::A, "Layer A", 474, 136, 137),
        field(P::ALevel, "Level", 618, 136, 65),
        field(P::APitch, "Pitch", 690, 136, 68),
        field(P::B, "Layer B", 474, 190, 137),
        field(P::BLevel, "Level", 618, 190, 65),
        field(P::BPitch, "Pitch", 690, 190, 68),
        field(P::C, "Layer C", 474, 244, 137),
        field(P::CLevel, "Level", 618, 244, 65),
        field(P::CPitch, "Pitch", 690, 244, 68),
        field(P::D, "Layer D", 474, 298, 137),
        field(P::DLevel, "Level", 618, 298, 65),
        field(P::DPitch, "Pitch", 690, 298, 68),
        field(P::Attack, "Attack", 264, 383, 78),
        field(P::Hold, "Hold", 347, 383, 78),
        field(P::Release, "Release", 430, 383, 78),
        field(P::Bloom, "B Bloom", 513, 383, 78),
        field(P::Mode, "B Grains", 596, 383, 78),
        field(P::Grain, "Size", 679, 383, 78),
        field(P::Room, "Reverb", 264, 438, 78),
        field(P::Decay, "Decay", 347, 438, 78),
        field(P::Echo, "Echo", 430, 438, 78),
        field(P::Time, "Delay", 513, 438, 78),
        field(P::Motion, "Motion", 596, 438, 78),
        field(P::Speed, "Cycle", 679, 438, 78),
    ];
}

#[cfg(windows)]
pub(crate) use editor::*;
