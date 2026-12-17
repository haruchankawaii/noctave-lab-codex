include!("../../shared/favorite_store.rs");

impl Favorites {
    pub fn orchestra() -> Self {
        let mut favorites = Self::new(crate::contract::NAME);
        if let Some(path) = favorites.path.as_deref() {
            if let Err(reason) = favorites.import_sections(path) {
                eprintln!("Could not import orchestral favorites: {reason}");
            }
            if let Ok(entries) = read(path) {
                favorites.entries = entries;
            }
        }
        favorites
    }

    /// Seed only once, preserving subsequent removals even for an empty list.
    fn import_sections(&self, path: &Path) -> io::Result<()> {
        if path.try_exists()? {
            return Ok(());
        }
        let Some(directory) = path.parent() else {
            return Ok(());
        };
        let mut entries = BTreeSet::new();
        for section in &crate::contract::LEGACY {
            let old = directory.join(format!("{}.txt", section.name));
            for index in read(&old)? {
                if index < section.count {
                    entries.insert(index + section.first);
                }
            }
        }
        if entries.is_empty() {
            return Ok(());
        }
        let lock = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path.with_extension("lock"))?;
        lock.lock()?;
        if path.try_exists()? {
            return Ok(());
        }
        let pending = path.with_extension("tmp");
        let mut output = File::create(&pending)?;
        for i in entries {
            writeln!(output, "{i}")?;
        }
        output.sync_all()?;
        drop(output);
        fs::rename(pending, path)?;
        REVISION.fetch_add(1, Ordering::AcqRel);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn imports_all_sections_once_and_respects_unstarring() {
        let directory = std::env::temp_dir().join(format!(
            "noctave-orchestra-stars-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&directory).unwrap();
        let path = directory.join("Orchestra.txt");
        let mut favorites = Favorites {
            path: Some(path.clone()),
            entries: BTreeSet::default(),
            revision: 0,
        };
        let mut expected = BTreeSet::new();
        for section in &crate::contract::LEGACY {
            let last = section.count - 1;
            let old = directory.join(format!("{}.txt", section.name));
            fs::write(old, format!("0\n{last}\n0\n{}\ninvalid\n", section.count)).unwrap();
            expected.extend([section.first, section.first + last]);
        }
        favorites.import_sections(&path).unwrap();
        favorites.refresh();
        assert_eq!(favorites.entries, expected);
        assert_eq!(read(&path).unwrap(), expected);
        for id in expected {
            favorites.toggle(id).unwrap();
        }
        favorites.import_sections(&path).unwrap();
        assert!(read(&path).unwrap().is_empty());
        for section in &crate::contract::LEGACY {
            fs::remove_file(directory.join(format!("{}.txt", section.name))).unwrap();
        }
        fs::remove_file(path.with_extension("lock")).unwrap();
        fs::remove_file(path).unwrap();
        fs::remove_dir(directory).unwrap();
    }
}
