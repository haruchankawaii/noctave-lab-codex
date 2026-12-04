use vst3::{Steinberg::TUID, uid};

use crate::patch::P;

pub(crate) type Engine = crate::engine::Keys;
pub(crate) const NAME: &str = "Noctave Ambient Keys";
pub(crate) const BANK_RESOURCE: &str = "Ambient Keys.pcm";
pub(crate) const BANK_MAGIC: &[u8; 8] = b"NCTKEY01";
pub(crate) const BANK_SOURCES: usize = crate::patch::SOUNDS.len();
pub(crate) const SUBCATEGORY: &str = "Instrument|Sampler";
pub(crate) const PROCESSOR_ID: TUID = uid(0xE6CF04F1, 0x5DBA493A, 0x9D281A85, 0x2F4B73C0);
pub(crate) const CONTROLLER_ID: TUID = uid(0x54F27938, 0xB10C4A62, 0x9CCD5472, 0xBD68A052);
pub(crate) const STATE_MAGIC: &[u8; 8] = b"NCTKEYS1";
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
        view::{Field, field},
    };

    pub(crate) const EDITOR_CLASS: &str = "NoctaveAmbientKeysEditor";
    pub(crate) const EDITOR_SUBTITLE: &str = "Sampled Keys & Ambient Textures";
    pub(crate) const EDITOR_GROUPS: [&str; 3] = ["Sample Layers", "Performance", "Space & Motion"];

    pub(crate) fn choices(parameter: P) -> &'static [&'static str] {
        PARAMS[parameter as usize].choices
    }

    pub(crate) const FIELDS: [Field; 16] = [
        field(P::Tone, "Tone", 394, 10, 112),
        field(P::Width, "Stereo Width", 517, 10, 112),
        field(P::Output, "Output", 654, 10, 111),
        field(P::A, "Layer A", 271, 169, 112),
        field(P::B, "Layer B", 394, 169, 112),
        field(P::Mix, "Layer B Mix", 517, 169, 112),
        field(P::Shift, "Layer B Pitch", 640, 169, 112),
        field(P::Mode, "Playback", 271, 293, 112),
        field(P::Attack, "Attack", 394, 293, 112),
        field(P::Hold, "Sustain Hold", 517, 293, 112),
        field(P::Release, "Release", 640, 293, 112),
        field(P::Bloom, "Layer B Bloom", 271, 417, 91),
        field(P::Room, "Reverb Mix", 369, 417, 91),
        field(P::Decay, "Reverb Time", 467, 417, 91),
        field(P::Echo, "Echo Mix", 565, 417, 91),
        field(P::Time, "Echo Time", 663, 417, 91),
    ];
}

#[cfg(windows)]
pub(crate) use editor::*;
