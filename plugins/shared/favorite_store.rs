use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};
static REVISION: AtomicU64 = AtomicU64::new(0);

pub struct Favorites {
    path: Option<PathBuf>,
    entries: BTreeSet<usize>,
    revision: u64,
}

impl Favorites {
    pub fn new(plugin: &str) -> Self {
        let dir = std::env::var_os("NOCTAVE_PRESET_FAVORITES_DIR")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("LOCALAPPDATA")
                    .map(|path| PathBuf::from(path).join("NoctaveLab/Preset Favorites"))
            });
        let path = dir.map(|dir| dir.join(format!("{plugin}.txt")));
        let entries = path
            .as_deref()
            .and_then(|path| read(path).ok())
            .unwrap_or_default();
        Self {
            path,
            entries,
            revision: REVISION.load(Ordering::Acquire),
        }
    }

    pub fn contains(&self, index: usize) -> bool {
        self.entries.contains(&index)
    }

    pub fn refresh(&mut self) -> bool {
        let revision = REVISION.load(Ordering::Acquire);
        if self.revision == revision {
            return false;
        }
        self.revision = revision;
        if let Some(entries) = self.path.as_deref().and_then(|path| read(path).ok())
            && self.entries != entries
        {
            self.entries = entries;
            return true;
        }
        false
    }

    pub fn toggle(&mut self, index: usize) -> io::Result<()> {
        let path = self
            .path
            .as_deref()
            .ok_or_else(|| io::Error::other("No preset preference folder"))?;
        fs::create_dir_all(path.parent().expect("favorite file has a parent"))?;
        let lock = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path.with_extension("lock"))?;
        lock.lock()?;
        let mut entries = read(path)?;
        if !entries.remove(&index) {
            entries.insert(index);
        }
        let pending = path.with_extension("tmp");
        {
            let mut output = File::create(&pending)?;
            for id in &entries {
                writeln!(output, "{id}")?;
            }
            output.sync_all()?;
        }
        fs::rename(pending, path)?;
        self.entries = entries;
        self.revision = REVISION.fetch_add(1, Ordering::AcqRel) + 1;
        Ok(())
    }
}

fn read(path: &Path) -> io::Result<BTreeSet<usize>> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(text
            .lines()
            .filter_map(|line| line.trim().parse().ok())
            .collect()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(BTreeSet::new()),
        Err(error) => Err(error),
    }
}
