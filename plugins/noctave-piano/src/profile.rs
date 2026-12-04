use vst3::{Steinberg::TUID, uid};

use crate::patch::{P, PARAMS};
pub(crate) type Engine = crate::engine::Piano;

pub(crate) const NAME: &str = "Noctave Piano";
pub(crate) const BANK_RESOURCE: &str = "Concert Grand.pcm";
pub(crate) const SUBCATEGORY: &str = "Instrument|Piano";
pub(crate) const PROCESSOR_ID: TUID = uid(0xCFB7E924, 0x4E194DBC, 0xAC304C40, 0xAA04765A);
pub(crate) const CONTROLLER_ID: TUID = uid(0xF1DE5CA8, 0x38EC47CC, 0xADC456C6, 0x8635CC3B);
pub(crate) const STATE_MAGIC: &[u8; 8] = b"NCTPST04";
pub(crate) const STATE_VERSION: u8 = 4;
pub(crate) const STATE_EXTRAS: &[(u8, P)] = &[(3, P::SustainHold), (4, P::Pedal)];
pub(crate) const TAIL_SECONDS: f32 = 8.0;

pub(crate) fn state_version(header: &[u8]) -> Option<u8> {
    match header {
        b"NCTPST01" => Some(1),
        b"NCTPST02" => Some(2),
        b"NCTPST03" => Some(3),
        value if value == STATE_MAGIC => Some(STATE_VERSION),
        _ => None,
    }
}

pub(crate) fn migrate_parameter(version: u8, id: usize, value: f32) -> f32 {
    if version == 1 {
        if id == P::Release as usize {
            let old_ms = 35.0 + value * (700.0 - 35.0);
            return PARAMS[id].normalized(old_ms);
        }
        if id == P::Hammer as usize || id == P::PedalNoise as usize {
            return 0.0;
        }
    }
    value
}

pub(crate) fn process_mode(engine: &mut Engine, offline: bool) {
    engine.offline = offline;
}

pub(crate) fn controller_parameter(cc: i16) -> Option<P> {
    Some(match cc {
        1 => P::Wheel,
        64 => P::MidiPedal,
        67 => P::Soft,
        129 => P::Bend,
        _ => return None,
    })
}

#[cfg(windows)]
mod editor {
    use super::P;
    use crate::view::{Field, field};

    pub(crate) const EDITOR_CLASS: &str = "NoctavePianoEditor";
    pub(crate) const EDITOR_SUBTITLE: &str = "Sampled Acoustic Grand";
    pub(crate) const EDITOR_GROUPS: [&str; 3] = ["Playing Response", "Mechanics", "Room & Halo"];

    pub(crate) fn choices(_parameter: P) -> &'static [&'static str] {
        &[]
    }

    pub(crate) const FIELDS: [Field; 15] = [
        field(P::PedalNoise, "Pedal Noise", 394, 10, 112),
        field(P::BendRange, "Bend Range", 517, 10, 112),
        field(P::Output, "Output", 654, 10, 111),
        field(P::Tone, "Brightness", 271, 169, 112),
        field(P::Touch, "Touch", 394, 169, 112),
        field(P::Width, "Stereo Width", 517, 169, 112),
        field(P::SustainHold, "Sustain Hold", 640, 169, 112),
        field(P::Release, "Damper Release", 271, 293, 112),
        field(P::Hammer, "Key Noise", 394, 293, 112),
        field(P::Resonance, "String Resonance", 517, 293, 112),
        field(P::Pedal, "Sustain Pedal", 640, 293, 112),
        field(P::Hall, "Room Mix", 271, 417, 112),
        field(P::Size, "Room Size", 394, 417, 112),
        field(P::Air, "Octave Halo", 517, 417, 112),
        field(P::Attack, "Attack Fade", 640, 417, 112),
    ];
}

#[cfg(windows)]
pub(crate) use editor::*;

#[cfg(test)]
mod tests {
    use crate::{
        patch::{EDITABLE_END, P, PARAMS, Patch},
        vst::{decode, encode},
    };

    #[test]
    fn release_accepts_two_seconds_and_reads_legacy_times() {
        let id = P::Release as usize;
        let control = PARAMS[id];
        assert_eq!(control.parse("2 s"), Some(1.0));
        assert_eq!(control.display(1.0), "2000 ms");

        let mut old = encode(Patch::from_program(0));
        old[..8].copy_from_slice(b"NCTPST01");
        old[8 + id * 4..12 + id * 4].copy_from_slice(&0.5_f32.to_le_bytes());
        assert!(
            (decode(&old[..8 + EDITABLE_END * 4])
                .unwrap()
                .plain(P::Release)
                - 367.5)
                .abs()
                < 0.001
        );
    }

    #[test]
    fn state_roundtrip_keeps_a_program_and_edits() {
        let mut patch = Patch::from_program(24);
        patch.apply(P::Air as usize, 0.315);
        patch.apply(P::Bend as usize, 1.0);
        patch.apply(P::SustainHold as usize, 0.44);
        patch.apply(P::Pedal as usize, 0.625);
        patch.apply(P::MidiPedal as usize, 0.875);
        let mut state = encode(patch);
        let restored = decode(&state).unwrap();
        assert_eq!(restored.0[..EDITABLE_END], patch.0[..EDITABLE_END]);
        assert_eq!(restored.plain(P::Program), 24.0);
        assert_eq!(restored.unit(P::Air), 0.315);
        assert_eq!(restored.unit(P::Bend), crate::patch::BEND_CENTER);
        assert_eq!(restored.unit(P::SustainHold), 0.44);
        assert_eq!(restored.unit(P::Pedal), 0.625);
        assert_eq!(restored.unit(P::MidiPedal), 0.0);

        let mut legacy = state[..state.len() - 4].to_vec();
        legacy[..8].copy_from_slice(b"NCTPST03");
        let legacy_patch = decode(&legacy).unwrap();
        assert_eq!(legacy_patch.unit(P::SustainHold), 0.44);
        assert_eq!(legacy_patch.unit(P::Pedal), 0.0);

        state[8..12].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(decode(&state).is_none());
    }
}
