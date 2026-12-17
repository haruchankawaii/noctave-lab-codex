use std::{
    fs, io,
    path::Path,
    sync::{Arc, Mutex, Weak},
};

use crate::profile::{BANK_MAGIC, BANK_RESOURCE, BANK_SOURCES};

#[path = "sample_pool.rs"]
mod pool;
pub use pool::{Mapping, RATE, Sample};
pub type Bank = pool::Pool<Box<[u8]>>;
const MAX_BYTES: u64 = 320 * 1024 * 1024;

static SHARED: Mutex<Weak<Bank>> = Mutex::new(Weak::new());

#[cfg(windows)]
pub fn clear_shared() {
    if let Ok(mut shared) = SHARED.lock() {
        *shared = Weak::new();
    }
}

impl Bank {
    pub fn shared(path: &Path) -> io::Result<Arc<Self>> {
        let mut shared = SHARED
            .lock()
            .map_err(|_| io::Error::other(format!("{BANK_RESOURCE} is unavailable")))?;
        if let Some(bank) = shared.upgrade() {
            return Ok(bank);
        }
        let bank = Arc::new(Self::open(path)?);
        *shared = Arc::downgrade(&bank);
        Ok(bank)
    }

    fn open(path: &Path) -> io::Result<Self> {
        let invalid = || {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("Invalid {BANK_RESOURCE}"),
            )
        };
        if !(16..=MAX_BYTES).contains(&fs::metadata(path)?.len()) {
            return Err(invalid());
        }
        let pcm = fs::read(path)?.into_boxed_slice();
        Self::parse(pcm, BANK_MAGIC, BANK_SOURCES)
    }
}
