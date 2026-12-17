use crate::{
    contract::LEGACY,
    patch::{EDITABLE_END, Patch},
};

const MAGIC: &[u8; 8] = b"NCORCH01";
pub const STATE_SIZE: usize = 8 + EDITABLE_END * 4;

pub fn encode(patch: Patch) -> [u8; STATE_SIZE] {
    let mut data = [0; STATE_SIZE];
    data[..8].copy_from_slice(MAGIC);
    for (out, v) in data[8..].as_chunks_mut::<4>().0.iter_mut().zip(patch.0) {
        out.copy_from_slice(&v.to_le_bytes());
    }
    data
}

pub fn size(header: &[u8]) -> Option<usize> {
    if header == MAGIC {
        return Some(STATE_SIZE);
    }
    LEGACY
        .iter()
        .find(|s| s.magic == header)
        .map(|s| 8 + s.saved * 4)
}

pub fn decode(data: &[u8]) -> Option<Patch> {
    let header = data.get(..8)?;
    if size(header)? != data.len() {
        return None;
    }
    let source = LEGACY.iter().find(|s| s.magic == header);
    let mut patch = Patch::from_program(0);
    for (i, bytes) in data[8..].as_chunks::<4>().0.iter().enumerate() {
        let mut v = f32::from_le_bytes(*bytes);
        if !(0.0..=1.0).contains(&v) {
            return None;
        }
        let id = if let Some(desc) = source {
            if i == 0 {
                v = desc.normalized(f64::from(v)) as f32;
            }
            desc.ids[i] as usize
        } else {
            i
        };
        if !patch.apply(id, v) {
            return None;
        }
    }
    Some(patch)
}
