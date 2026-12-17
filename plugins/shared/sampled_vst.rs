// The host owns VST3 pointers and buffer lengths. Keep raw ABI access here,
// away from the synthesizer, and reject missing or incompatible buffers.
#![allow(non_snake_case, unsafe_op_in_unsafe_fn)]

use crate::{bank::Bank, patch::EDITABLE_END, profile::STATE_MAGIC};

include!("sampled_runtime.rs");

const LEGACY_STATE_SIZE: usize = 8 + 4 * EDITABLE_END;
const STATE_SIZE: usize = LEGACY_STATE_SIZE + 4 * STATE_EXTRAS.len();

pub(crate) fn encode(patch: Patch) -> [u8; STATE_SIZE] {
    let mut bytes = [0; STATE_SIZE];
    bytes[..8].copy_from_slice(STATE_MAGIC);
    for (destination, value) in bytes[8..LEGACY_STATE_SIZE]
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(patch.0)
    {
        *destination = value.to_le_bytes();
    }
    for (chunk, &(_, id)) in bytes[LEGACY_STATE_SIZE..]
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(STATE_EXTRAS)
    {
        *chunk = patch.0[id as usize].to_le_bytes();
    }
    bytes
}

fn state_extras(version: u8) -> impl Iterator<Item = usize> {
    STATE_EXTRAS
        .iter()
        .filter_map(move |&(since, id)| (version >= since).then_some(id as usize))
}

fn state_size(version: u8) -> usize {
    LEGACY_STATE_SIZE + 4 * state_extras(version).count()
}

pub(crate) fn decode(bytes: &[u8]) -> Option<Patch> {
    let version = profile::state_version(bytes.get(..8)?)?;
    if bytes.len() != state_size(version) {
        return None;
    }
    let mut patch = Patch::from_program(0);
    let ids = (0..EDITABLE_END).chain(state_extras(version));
    for (id, chunk) in ids.zip(bytes[8..].as_chunks::<4>().0) {
        let value = f32::from_le_bytes(*chunk);
        if !(0.0..=1.0).contains(&value) {
            return None;
        }
        let value = profile::migrate_parameter(version, id, value);
        if !patch.apply(id, value) {
            return None;
        }
    }
    Some(patch)
}

fn encoded_size(header: &[u8]) -> Option<usize> {
    Some(state_size(profile::state_version(header)?))
}

struct Processor {
    engine: Mutex<Engine>,
    rate: AtomicU32,
}

impl Class for Processor {
    type Interfaces = (IComponent, IAudioProcessor, IProcessContextRequirements);
}

impl Processor {
    fn new(bank: std::sync::Arc<Bank>) -> Self {
        Self {
            engine: Mutex::new(Engine::new(bank, 48_000.0)),
            rate: AtomicU32::new(48_000.0f32.to_bits()),
        }
    }
}

pub(crate) struct EditorState {
    pub patch: Cell<Patch>,
    handler: RefCell<Option<ComPtr<IComponentHandler>>>,
}

impl EditorState {
    fn new() -> Self {
        Self {
            patch: Cell::new(Patch::from_program(0)),
            handler: RefCell::new(None),
        }
    }
}

impl Class for Controller {
    type Interfaces = (IEditController, IUnitInfo, IMidiMapping);
}
