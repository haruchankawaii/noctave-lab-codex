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
pub(crate) const STATE_MAGIC: &[u8; 8] = b"NCPULS03";
pub(crate) const STATE_VERSION: u8 = 3;
pub(crate) const STATE_EXTRAS: &[(u8, P)] = &[];
pub(crate) const TAIL_SECONDS: f32 = 20.0;

pub(crate) fn state_version(header: &[u8]) -> Option<u8> {
    if header == b"NCPULS01" {
        Some(1)
    } else if header == b"NCPULS02" {
        Some(2)
    } else {
        (header == STATE_MAGIC).then_some(STATE_VERSION)
    }
}

pub(crate) fn migrate_parameter(version: u8, id: usize, value: f32) -> f32 {
    if id == P::Program as usize && version < 3 {
        let offset = crate::patch::ELECTRONIC;
        let program = if version == 1 {
            crate::patch::LIVE_KITS + (value * 59.).round() as usize
        } else {
            (value * 71.).round() as usize
        };
        return crate::patch::PARAMS[id].normalized((offset + program) as f32);
    }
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
    pub(crate) const EDITOR_SUBTITLE: &str = "Electronic + Live   /   Bass on MIDI 24-35";
    pub(crate) const EDITOR_GROUPS: [&str; 3] = ["Drum pads    /    Click to audition", "", "Mix"];
    pub(crate) fn choices(parameter: P) -> &'static [&'static str] {
        PARAMS[parameter as usize].choices
    }
    #[rustfmt::skip]
    const ELECTRO:[[&str;16];crate::patch::ELECTRONIC]=[
        ["Kick", "Perc", "Snare", "Clap", "Ghost", "Low tom", "Closed hat", "Mid tom", "Glitch", "High tom", "Open hat", "Tick", "Roll", "Crash", "Bass hit", "Snare alt"],
        ["Kick", "Perc", "Snare", "Clap", "Ghost", "Low tom", "Closed hat", "Mid tom", "Glitch", "High tom", "Open hat", "Tick", "Roll", "Ride", "Impact", "Snare alt"],
        ["Kick", "Perc", "Snare", "Clap", "Ghost", "Low tom", "Closed hat", "Mid tom", "Glitch", "High tom", "Open hat", "Tick", "Roll", "Ride", "Impact", "Snare alt"],
        ["Kick", "Perc", "Snare", "Clap", "Ghost", "Low tom", "Closed hat", "Mid tom", "Glitch", "High tom", "Open hat", "Tick", "Roll", "Crash", "Sub drop", "Snare alt"],
        ["Kick", "Perc", "Snare", "Clap", "Ghost", "Low tom", "Closed hat", "Mid tom", "Snare FX", "High tom", "Open hat", "Tick", "Roll", "Crash", "Accent", "Snare alt"],
        ["Kick", "Perc", "Snare", "Clap", "Ghost", "Low tom", "Closed hat", "Mid tom", "Glitch", "High tom", "Open hat", "Tick", "Roll", "Crash", "Hat roll", "Snare alt"],
        ["Kick", "Perc", "Snare", "Clap", "Ghost", "Low tom", "Closed hat", "Mid tom", "Snare FX", "High tom", "Open hat", "Tick", "Roll", "Crash", "Hat roll", "Snare alt"],
        ["Kick", "Perc", "Snare", "Clap", "Ghost", "Low tom", "Closed hat", "Mid tom", "Glitch", "High tom", "Open hat", "Tick", "Roll", "Crash", "Hat roll", "Snare alt"],
        ["Kick", "Perc", "Snare", "Clap", "Ghost", "Low tom", "Closed hat", "Mid tom", "Snare FX", "High tom", "Open hat", "Tick", "Roll", "Ride", "Bell", "Snare alt"],
        ["Kick", "Perc", "Snare", "Clap", "Ghost", "Low tom", "Closed hat", "Mid tom", "Snare FX", "High tom", "Open hat", "Tick", "Roll", "Crash", "Bell", "Snare alt"],
        ["Kick", "Perc", "Snare", "Snare B", "Ghost", "Low tom", "Closed hat", "Mid tom", "Glitch", "High tom", "Open hat", "Tick", "Roll", "Crash", "Accent", "Snare alt"],
        ["Kick", "Perc", "Snare", "Clap", "Ghost", "Low tom", "Closed hat", "Mid tom", "Glitch", "High tom", "Open hat", "Tick", "Roll", "Ride", "Stab", "Snare alt"],
        ["Kick", "Perc", "Snare", "Clap", "Ghost", "Low tom", "Closed hat", "Mid tom", "Snare FX", "High tom", "Open hat", "Tick", "Roll", "Crash", "Snap", "Snare alt"],
        ["Kick", "Perc", "Snare", "Clap", "Ghost", "Low tom", "Closed hat", "Mid tom", "Snare FX", "High tom", "Open hat", "Tick", "Roll", "Crash", "Snap", "Snare alt"],
        ["Kick", "Perc", "Snare", "Clap", "Ghost", "Low tom", "Closed hat", "Mid tom", "Snare FX", "High tom", "Open hat", "Tick", "Roll", "Crash", "Snap", "Snare alt"],
        ["Kick", "Perc", "Snare", "Snare B", "Ghost", "Low tom", "Closed hat", "Mid tom", "Glitch", "High tom", "Open hat", "Tick", "Roll", "Ride", "Snap", "Snare alt"],
        ["Kick", "Perc", "Snare", "Clap", "Ghost", "Low tom", "Closed hat", "Mid tom", "Glitch", "High tom", "Open hat", "Tick", "Roll", "Ride", "Shaker", "Snare alt"],
        ["Kick", "Perc", "Snare", "Snare B", "Ghost", "Low tom", "Closed hat", "Mid tom", "Glitch", "High tom", "Open hat", "Tick", "Roll", "Ride", "Shaker", "Snare alt"],
        ["Kick", "Perc", "Snare", "Snare B", "Ghost", "Low tom", "Closed hat", "Mid tom", "Snare FX", "High tom", "Open hat", "Tick", "Roll", "Crash", "Shaker", "Snare alt"],
        ["Kick", "Perc", "Snare", "Snare B", "Ghost", "Low tom", "Closed hat", "Mid tom", "Glitch", "High tom", "Open hat", "Tick", "Roll", "Crash", "Cowbell", "Snare alt"],
        ["Kick", "Perc", "Snare", "Snare B", "Ghost", "Low tom", "Closed hat", "Mid tom", "Snare FX", "High tom", "Open hat", "Tick", "Roll", "Crash", "Bass hit", "Snare alt"],
        ["Kick", "Perc", "Snare", "Snare B", "Ghost", "Low tom", "Closed hat", "Mid tom", "Glitch", "High tom", "Open hat", "Tick", "Roll", "Crash", "Stab", "Snare alt"],
        ["Kick", "Perc", "Snare", "Clap", "Ghost", "Low tom", "Closed hat", "Mid tom", "Glitch", "High tom", "Open hat", "Tick", "Roll", "Crash", "Bass hit", "Snare alt"],
        ["Kick", "Perc", "Snare", "Snare B", "Ghost", "Low tom", "Closed hat", "Mid tom", "Snare FX", "High tom", "Open hat", "Tick", "Roll", "Crash", "Hat roll", "Snare alt"],
        ["Kick", "Perc", "Snare", "Snare B", "Ghost", "Low tom", "Closed hat", "Mid tom", "Snare FX", "High tom", "Open hat", "Tick", "Roll", "Crash", "Bass hit", "Snare alt"],
        ["Kick", "Perc", "Snare", "Snare B", "Ghost", "Low tom", "Closed hat", "Mid tom", "Glitch", "High tom", "Open hat", "Tick", "Roll", "Crash", "Cowbell", "Snare alt"],
        ["Kick", "Perc", "Snare", "Clap", "Ghost", "Low tom", "Closed hat", "Mid tom", "Snare FX", "High tom", "Open hat", "Tick", "Roll", "Crash", "Cowbell", "Snare alt"],
        ["Kick", "Perc", "Snare", "Clap", "Ghost", "Low tom", "Closed hat", "Mid tom", "Snare FX", "High tom", "Open hat", "Tick", "Roll", "Crash", "Stab", "Snare alt"],
        ["Kick", "Perc", "Snare", "Snare B", "Ghost", "Low tom", "Closed hat", "Mid tom", "Glitch", "High tom", "Open hat", "Tick", "Roll", "Crash", "Accent", "Snare alt"],
        ["Kick", "Perc", "Snare", "Snare B", "Ghost", "Low tom", "Closed hat", "Mid tom", "Glitch", "High tom", "Open hat", "Tick", "Roll", "Ride", "Stab", "Snare alt"],
        ["Kick", "Perc", "Snare", "Snare B", "Ghost", "Low tom", "Closed hat", "Mid tom", "Snare FX", "High tom", "Open hat", "Tick", "Roll", "Crash", "Stab", "Snare alt"],
        ["Kick", "Perc", "Snare", "Snare B", "Ghost", "Low tom", "Closed hat", "Mid tom", "Glitch", "High tom", "Open hat", "Tick", "Roll", "Ride", "Cowbell", "Snare alt"],
        ["Kick", "Perc", "Snare", "Snare B", "Ghost", "Low tom", "Closed hat", "Mid tom", "Snare FX", "High tom", "Open hat", "Tick", "Roll", "Crash", "Stab", "Snare alt"],
        ["Kick", "Perc", "Snare", "Snare B", "Ghost", "Low tom", "Closed hat", "Mid tom", "Glitch", "High tom", "Open hat", "Tick", "Roll", "Crash", "Stab", "Snare alt"],
        ["Kick", "Perc", "Snare", "Snare B", "Ghost", "Low tom", "Closed hat", "Mid tom", "Snare FX", "High tom", "Open hat", "Tick", "Roll", "Crash", "Shaker", "Snare alt"],
        ["Kick", "Perc", "Snare", "Snare B", "Ghost", "Low tom", "Closed hat", "Mid tom", "Glitch", "High tom", "Open hat", "Tick", "Roll", "Ride", "Cowbell", "Snare alt"],
    ];
    #[rustfmt::skip]
    const CAPTIONS:[[&str;16];crate::patch::LIVE_KITS]=[
        ["Kick", "Side stick", "Snare", "Claps", "Edge", "Floor 22", "Closed hat", "Tom 18", "Snap L", "Tom 14", "Open hat", "Shaker", "Roll", "Crash", "Stack", "Ride"],
        ["Kick", "Side stick", "Snare", "Handclap", "Edge", "Low tom", "Tight hat", "Mid tom", "Snap R", "High tom", "Half hat", "Egg shaker", "Roll", "Sizzle", "Triangle", "Flat ride"],
        ["Bass drum", "Rimshot", "Aluminum", "Clap", "Steel", "Mahogany", "Pedal hat", "Sapele", "Block", "Ash", "Loose hat", "Cabasa", "Roll", "China", "Vibraslap", "Ride bell"],
        ["Dirty kick", "Rimshot", "Snare 13", "Clap", "Edge", "Tom 22", "Closed hat", "Tom 14", "Snap L", "Tom 13", "Open hat", "Shaker", "Roll", "Crash", "Agogo", "Ride"],
        ["Jazz kick", "Cross stick", "Snare", "Clap", "Buzz", "Floor tom", "Closed hat", "Timbale", "Snap R", "Rack tom", "Open hat", "Bells", "Roll", "Crash", "Triangle", "Ride"],
        ["Cajon", "Edge", "Brush", "Fingerclap", "Dig", "Tom 16", "Closed hat", "Tom 12", "Cheek", "Tom 10", "Open hat", "Maracas", "Roll", "Crash", "Flutter", "Ride"],
        ["Open kick", "Side stick", "Maple", "Clap", "Muted", "Conga low", "Closed hat", "Conga high", "Claves", "Timbale", "Open hat", "Tambourine", "Roll", "Sizzle", "Agogo", "Sizzle ride"],
        ["Kick", "Side stick", "Snare 14", "Clap", "Snare 22", "Low bongo", "Pedal hat", "Hi bongo", "Block", "Tom 8", "Loose hat", "Egg shaker", "Roll", "Crash bow", "Cuica", "Ride bell"],
        ["Kick 22", "Rimshot", "Alder", "Clap", "Off centre", "Low bongo", "Pedal hat", "Hi bongo", "Block", "Mute conga", "Half hat", "Maracas", "Roll", "Cracked", "Guiro", "Ride bell"],
        ["March kick", "Rimshot", "Birch 13", "Clap", "Birch 14", "Djembe", "Pedal hat", "Tom 13", "Block", "Darbouka", "Half hat", "Tambourine", "Roll", "China", "Ziggurat", "Cowbell"],
        ["Stomp", "Shoulder", "Chest L", "Clap", "Chest R", "Belly", "Cheek L", "Side", "Cheek R", "Head", "Cheek out", "Tambourine", "Roll", "Splash", "Heel", "Half stomp"],
        ["Cajon", "Castanets", "Maple", "Clap", "Wood", "Darbuka", "Pedal hat", "Bongo 1", "Claves", "Bongo 2", "Loose hat", "Tambourine", "Roll", "Guiro", "Cuica", "Cowbell"],
    ];
    pub(crate) const FIELDS: [Field; 30] = [
        field(P::Tone, "Tone", 375, 10, 85),
        field(P::Drive, "Drive", 472, 10, 85),
        field(P::Room, "Room", 569, 10, 85),
        field(P::Output, "Output", 666, 10, 90),
        field(P::Kick, "Kick", 271, 396, 87),
        field(P::Snare, "Snare / Clap", 368, 396, 90),
        field(P::Hats, "Hats", 468, 396, 88),
        field(P::Perc, "Perc / FX", 566, 396, 88),
        field(P::Sub, "Bass", 664, 396, 92),
        field(P::Tune, "Drum tune", 271, 448, 87),
        field(P::Length, "Decay", 368, 448, 90),
        field(P::Velocity, "Velocity", 468, 448, 88),
        field(P::Width, "Width", 566, 448, 88),
        field(P::Human, "Humanize", 664, 448, 92),
        crate::view::pad(P::Hit, "Kick", 0, &CAPTIONS, &ELECTRO),
        crate::view::pad(P::Hit, "Rim", 1, &CAPTIONS, &ELECTRO),
        crate::view::pad(P::Hit, "Snare", 2, &CAPTIONS, &ELECTRO),
        crate::view::pad(P::Hit, "Clap", 3, &CAPTIONS, &ELECTRO),
        crate::view::pad(P::Hit, "Ghost", 4, &CAPTIONS, &ELECTRO),
        crate::view::pad(P::Hit, "Low tom", 5, &CAPTIONS, &ELECTRO),
        crate::view::pad(P::Hit, "Closed hat", 6, &CAPTIONS, &ELECTRO),
        crate::view::pad(P::Hit, "Mid tom", 7, &CAPTIONS, &ELECTRO),
        crate::view::pad(P::Hit, "Snap", 8, &CAPTIONS, &ELECTRO),
        crate::view::pad(P::Hit, "High tom", 9, &CAPTIONS, &ELECTRO),
        crate::view::pad(P::Hit, "Open hat", 10, &CAPTIONS, &ELECTRO),
        crate::view::pad(P::Hit, "Shaker", 11, &CAPTIONS, &ELECTRO),
        crate::view::pad(P::Hit, "Roll", 12, &CAPTIONS, &ELECTRO),
        crate::view::pad(P::Hit, "Crash", 13, &CAPTIONS, &ELECTRO),
        crate::view::pad(P::Hit, "Accent", 14, &CAPTIONS, &ELECTRO),
        crate::view::pad(P::Hit, "Ride", 15, &CAPTIONS, &ELECTRO),
    ];
}
#[cfg(windows)]
pub(crate) use editor::*;
