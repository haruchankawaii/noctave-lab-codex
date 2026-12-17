//! A single read-only mapping per recording bank, shared by all instances.
//! Only headers and zone tables are read during instantiation.
use std::{
    fs::File,
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, Weak},
};

#[path = "../../shared/sample_pool.rs"]
mod pool;
pub use pool::{Mapping, RATE, Sample};
pub type Bank = pool::Pool<Storage>;

#[cfg(windows)]
pub struct Storage {
    data: memmap2::Mmap,
    _file: File,
}

#[cfg(not(windows))]
pub type Storage = Box<[u8]>;

#[cfg(windows)]
impl AsRef<[u8]> for Storage {
    fn as_ref(&self) -> &[u8] {
        &self.data
    }
}

use crate::{percussion, strings, voices, winds};
const SPECS: [(&str, &[u8; 8], usize); 5] = [
    ("Strings.pcm", b"NCTSTR01", strings::patch::SOURCE_COUNT),
    ("Winds.pcm", b"NCTWND01", winds::patch::SOURCE_COUNT),
    ("Voices.pcm", b"NCTVOX01", voices::patch::SOURCE_COUNT),
    (
        "CinematicPercussion.pcm",
        b"NCTPRC01",
        percussion::patch::SOURCE_COUNT,
    ),
    ("Gallery.pcm", b"NCGAL001", 17),
];

pub struct Library {
    root: PathBuf,
    pub strings: Arc<Bank>,
    pub winds: Arc<Bank>,
    pub voices: Arc<Bank>,
    pub percussion: Arc<Bank>,
    pub gallery: Arc<Bank>,
}

fn map(path: &Path) -> io::Result<Storage> {
    let mut options = File::options();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(1); // FILE_SHARE_READ, no replacement or writes.
    }
    let file = options.open(path)?;
    if !(16..=1024 * 1024 * 1024).contains(&file.metadata()?.len()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid bank size",
        ));
    }
    #[cfg(windows)]
    {
        // SAFETY: opening for shared reads alone excludes writers, including
        // pre-existing writable handles. Keep the handle for the mapping's life.
        let data = unsafe { memmap2::Mmap::map(&file)? };
        Ok(Storage { data, _file: file })
    }
    #[cfg(not(windows))]
    {
        use std::io::Read;
        let mut buf = Vec::new();
        file.take(1024 * 1024 * 1024 + 1).read_to_end(&mut buf)?;
        Ok(buf.into_boxed_slice())
    }
}

#[cfg(test)]
pub fn open_family(path: &Path) -> io::Result<Arc<Bank>> {
    let data = map(path)?;
    let bytes: &[u8] = data.as_ref();
    let (_, magic, count) = SPECS
        .iter()
        .find(|(_, magic, _)| bytes.starts_with(*magic))
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Unknown sample bank"))?;
    Ok(Arc::new(Bank::parse(data, magic, *count)?))
}

static SHARED: Mutex<Weak<Library>> = Mutex::new(Weak::new());

pub fn clear_shared() {
    if let Ok(mut shared) = SHARED.lock() {
        *shared = Weak::new();
    }
}

impl Library {
    pub fn shared(path: &Path) -> io::Result<Arc<Self>> {
        let root = path.parent().ok_or(io::ErrorKind::NotFound)?;
        let mut shared = SHARED
            .lock()
            .map_err(|_| io::Error::other("Library unavailable"))?;
        if let Some(existing) = shared.upgrade()
            && existing.root == root
        {
            return Ok(existing);
        }
        let load = |(file, magic, count): (&str, &[u8; 8], usize)| -> io::Result<_> {
            let data = map(&root.join(file))?;
            Ok(Arc::new(Bank::parse(data, magic, count)?))
        };
        let library = Arc::new(Self {
            root: root.to_owned(),
            strings: load(SPECS[0])?,
            winds: load(SPECS[1])?,
            voices: load(SPECS[2])?,
            percussion: load(SPECS[3])?,
            gallery: load(SPECS[4])?,
        });
        *shared = Arc::downgrade(&library);
        Ok(library)
    }
}
