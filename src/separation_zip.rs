//! Bounded, read-only ZIP decoding into a fresh, owned separation job folder.
use crate::separation::{self, Manifest};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

const MAX_ENTRIES: u64 = 9;
const MAX_METADATA: u64 = 1024 * 1024;
const MAX_CENTRAL: u64 = 128 * 1024;
const MAX_FRAMES: u64 = 44_100 * 60 * 30;
const MAX_WAVE: u64 = MAX_FRAMES * 8 + 4096;
const MAX_ARCHIVE: u64 = MAX_WAVE * 7 + MAX_METADATA * 2 + MAX_CENTRAL + 4096;

fn cancelled(flag: &AtomicBool) -> Result<(), String> {
    if flag.load(Ordering::Relaxed) {
        Err("Separation import cancelled".into())
    } else {
        Ok(())
    }
}

fn invalid() -> String {
    "Choose the complete ZIP downloaded from the Noctave Colab notebook".into()
}

fn u16_at(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes(bytes[offset..offset + 2].try_into().unwrap())
}
fn u32_at(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}
fn u64_at(bytes: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes(bytes[offset..offset + 8].try_into().unwrap())
}

fn safe_name(name: &str) -> Result<(), String> {
    let path = Path::new(name);
    if name.is_empty()
        || name.len() > 512
        || path.is_absolute()
        || name.contains(['\\', ':', '"', '<', '>', '|', '?', '*'])
        || name.chars().any(|c| c.is_control())
        || path
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
    {
        return Err("ZIP contains an unsafe filename".into());
    }
    for part in name.split('/') {
        let base = part
            .split('.')
            .next()
            .unwrap_or_default()
            .trim_end_matches(' ')
            .to_ascii_uppercase();
        if part.is_empty()
            || part == "."
            || part == ".."
            || part.ends_with(['.', ' '])
            || matches!(
                base.as_str(),
                "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
            )
            || base
                .strip_prefix("COM")
                .or_else(|| base.strip_prefix("LPT"))
                .is_some_and(|suffix| {
                    matches!(
                        suffix,
                        "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                    )
                })
        {
            return Err("ZIP contains an unsafe filename".into());
        }
    }
    Ok(())
}

/// zip 2.x collapses duplicate names while opening its central directory. Inspect
/// that bounded directory first, so duplicates and excessive entry counts cannot
/// disappear before validation or cause unbounded metadata allocation.
fn central_names(file: &mut File, flag: &AtomicBool) -> Result<Vec<String>, String> {
    cancelled(flag)?;
    let length = file.metadata().map_err(|e| e.to_string())?.len();
    if !(22..=MAX_ARCHIVE).contains(&length) {
        return Err(invalid());
    }
    let tail_length = length.min(65_535 + 22) as usize;
    file.seek(SeekFrom::End(-(tail_length as i64)))
        .map_err(|e| e.to_string())?;
    let mut tail = vec![0; tail_length];
    file.read_exact(&mut tail).map_err(|e| e.to_string())?;
    let end = (0..=tail.len() - 22)
        .rev()
        .find(|&i| {
            tail[i..i + 4] == [0x50, 0x4b, 0x05, 0x06]
                && i + 22 + usize::from(u16_at(&tail, i + 20)) == tail.len()
        })
        .ok_or_else(invalid)?;
    let eocd_offset = length - tail_length as u64 + end as u64;
    if u16_at(&tail, end + 4) != 0 || u16_at(&tail, end + 6) != 0 {
        return Err("Split ZIP archives are unsupported".into());
    }
    let mut count = u64::from(u16_at(&tail, end + 10));
    let mut central_size = u64::from(u32_at(&tail, end + 12));
    let mut central_offset = u64::from(u32_at(&tail, end + 16));
    let mut central_end = eocd_offset;
    if count == u64::from(u16::MAX)
        || central_size == u64::from(u32::MAX)
        || central_offset == u64::from(u32::MAX)
    {
        if eocd_offset < 20 {
            return Err(invalid());
        }
        file.seek(SeekFrom::Start(eocd_offset - 20))
            .map_err(|e| e.to_string())?;
        let mut locator = [0; 20];
        file.read_exact(&mut locator).map_err(|e| e.to_string())?;
        if u32_at(&locator, 0) != 0x07064b50
            || u32_at(&locator, 4) != 0
            || u32_at(&locator, 16) != 1
        {
            return Err(invalid());
        }
        central_end = u64_at(&locator, 8);
        if central_end
            .checked_add(56)
            .is_none_or(|v| v > eocd_offset - 20)
        {
            return Err(invalid());
        }
        file.seek(SeekFrom::Start(central_end))
            .map_err(|e| e.to_string())?;
        let mut zip64 = [0; 56];
        file.read_exact(&mut zip64).map_err(|e| e.to_string())?;
        let record_length = u64_at(&zip64, 4);
        if u32_at(&zip64, 0) != 0x06064b50
            || !(44..=4096).contains(&record_length)
            || central_end.checked_add(12 + record_length) != Some(eocd_offset - 20)
            || u32_at(&zip64, 16) != 0
            || u32_at(&zip64, 20) != 0
            || u64_at(&zip64, 24) != u64_at(&zip64, 32)
        {
            return Err(invalid());
        }
        count = u64_at(&zip64, 32);
        central_size = u64_at(&zip64, 40);
        central_offset = u64_at(&zip64, 48);
    } else if u16_at(&tail, end + 8) != u16_at(&tail, end + 10) {
        return Err(invalid());
    }
    if !(4..=MAX_ENTRIES).contains(&count)
        || central_size > MAX_CENTRAL
        || central_size < 46 * count
        || central_offset.checked_add(central_size) != Some(central_end)
    {
        return Err("ZIP has too many files or invalid metadata".into());
    }
    file.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
    let mut first = [0; 4];
    file.read_exact(&mut first).map_err(|e| e.to_string())?;
    if first != [0x50, 0x4b, 0x03, 0x04] {
        return Err(invalid());
    }
    file.seek(SeekFrom::Start(central_offset))
        .map_err(|e| e.to_string())?;
    let mut central = vec![0; central_size as usize];
    file.read_exact(&mut central).map_err(|e| e.to_string())?;
    let mut at = 0;
    let mut names = Vec::new();
    let mut unique = HashSet::new();
    for _ in 0..count {
        cancelled(flag)?;
        if central.len() - at < 46 || u32_at(&central, at) != 0x02014b50 {
            return Err(invalid());
        }
        let name_length = usize::from(u16_at(&central, at + 28));
        let extra_length = usize::from(u16_at(&central, at + 30));
        let comment_length = usize::from(u16_at(&central, at + 32));
        let next = at + 46 + name_length + extra_length + comment_length;
        if next > central.len() || u16_at(&central, at + 34) != 0 {
            return Err(invalid());
        }
        let name = std::str::from_utf8(&central[at + 46..at + 46 + name_length])
            .map_err(|_| invalid())?
            .to_string();
        safe_name(&name)?;
        if !unique.insert(name.to_lowercase()) {
            return Err("ZIP contains duplicate filenames".into());
        }
        names.push(name);
        at = next;
    }
    if at != central.len() {
        return Err(invalid());
    }
    Ok(names)
}

fn copy_bounded(
    input: &mut impl Read,
    output: &mut impl Write,
    declared: u64,
    limit: u64,
    flag: &AtomicBool,
) -> Result<(), String> {
    if declared > limit {
        return Err("ZIP file exceeds the allowed result size".into());
    }
    let mut buffer = [0; 64 * 1024];
    let mut copied = 0_u64;
    loop {
        cancelled(flag)?;
        let n = input.read(&mut buffer).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        copied += n as u64;
        if copied > limit || copied > declared {
            return Err("ZIP file expands beyond its declared result size".into());
        }
        output.write_all(&buffer[..n]).map_err(|e| e.to_string())?;
    }
    cancelled(flag)?;
    if copied != declared {
        return Err("ZIP contains an incomplete result file".into());
    }
    Ok(())
}

struct OwnedExtraction {
    root: PathBuf,
    files: Vec<PathBuf>,
    directories: Vec<PathBuf>,
    retained: bool,
}
impl OwnedExtraction {
    fn create(destination: &Path) -> Result<Self, String> {
        let parent = destination.parent().ok_or("No import destination parent")?;
        let parent = parent.canonicalize().map_err(|e| e.to_string())?;
        let name = destination
            .file_name()
            .ok_or("Invalid import destination")?;
        if destination
            .components()
            .next_back()
            .is_none_or(|c| !matches!(c, Component::Normal(_)))
        {
            return Err("Invalid import destination".into());
        }
        let root = parent.join(name);
        if !root.starts_with(&parent) || fs::symlink_metadata(&root).is_ok() {
            return Err("Import destination must be a fresh result folder".into());
        }
        fs::create_dir(&root).map_err(|e| e.to_string())?;
        Ok(Self {
            directories: vec![root.clone()],
            root,
            files: Vec::new(),
            retained: false,
        })
    }
    fn create_file(&mut self, name: &str) -> Result<File, String> {
        safe_name(name)?;
        let target = self.root.join(name);
        let parent = target.parent().ok_or("Invalid ZIP path")?;
        let mut current = self.root.clone();
        for component in parent
            .strip_prefix(&self.root)
            .map_err(|e| e.to_string())?
            .components()
        {
            current.push(component);
            if !self.directories.contains(&current) {
                fs::create_dir(&current).map_err(|e| e.to_string())?;
                self.directories.push(current.clone());
            }
        }
        let resolved = parent.canonicalize().map_err(|e| e.to_string())?;
        if !resolved.starts_with(&self.root) {
            return Err("ZIP destination changed during import".into());
        }
        let file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)
            .map_err(|e| e.to_string())?;
        self.files.push(target);
        Ok(file)
    }
}
impl Drop for OwnedExtraction {
    fn drop(&mut self) {
        if !self.retained {
            for file in self.files.iter().rev() {
                let _ = fs::remove_file(file);
            }
            for directory in self.directories.iter().rev() {
                let _ = fs::remove_dir(directory);
            }
        }
    }
}

/// Extract only the notebook's bounded manifest, stereo WAVs and optional report.
/// The source ZIP stays unchanged; no project edits occur until full validation.
pub fn extract_bundle(
    path: &Path,
    destination: &Path,
    flag: &AtomicBool,
) -> Result<PathBuf, String> {
    cancelled(flag)?;
    if fs::symlink_metadata(destination).is_ok() {
        return Err("Import destination must be a fresh result folder".into());
    }
    let mut source = File::open(path).map_err(|e| e.to_string())?;
    let names = central_names(&mut source, flag)?;
    source.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(source).map_err(|e| e.to_string())?;
    if archive.len() != names.len() || archive.offset() != 0 {
        return Err(invalid());
    }
    for (index, name) in names.iter().enumerate() {
        let entry = archive.by_index(index).map_err(|e| e.to_string())?;
        let regular = entry
            .unix_mode()
            .is_none_or(|mode| matches!(mode & 0o170000, 0 | 0o100000));
        if !entry.is_file() || !regular || entry.encrypted() || entry.name() != name.as_str() {
            return Err("ZIP must contain regular, unencrypted result files".into());
        }
    }
    let mut manifest_bytes = Vec::new();
    {
        let mut entry = archive.by_name("manifest.json").map_err(|_| invalid())?;
        let declared = entry.size();
        copy_bounded(
            &mut entry,
            &mut manifest_bytes,
            declared,
            MAX_METADATA,
            flag,
        )?;
    }
    let manifest: Manifest = serde_json::from_slice(&manifest_bytes)
        .map_err(|e| format!("Invalid separation manifest: {e}"))?;
    if !matches!(manifest.schema_version, 1 | 2)
        || manifest.sample_rate != 44_100
        || manifest.channels != 2
        || !(1..=MAX_FRAMES).contains(&manifest.frames)
        || !(2..=if manifest.schema_version == 2 { 6 } else { 5 }).contains(&manifest.stems.len())
    {
        return Err("Unsupported separation ZIP manifest".into());
    }
    let wave_limit = manifest.frames * 8 + 4096;
    let mut limits = HashMap::from([
        ("manifest.json".to_string(), MAX_METADATA),
        ("report.json".to_string(), MAX_METADATA),
    ]);
    let mut unique = HashSet::from(["manifest.json".to_string(), "report.json".to_string()]);
    for name in
        std::iter::once(&manifest.source.file).chain(manifest.stems.iter().map(|stem| &stem.file))
    {
        safe_name(name)?;
        if !name.to_ascii_lowercase().ends_with(".wav") || !unique.insert(name.to_lowercase()) {
            return Err("ZIP manifest has duplicate or invalid audio filenames".into());
        }
        limits.insert(name.clone(), wave_limit);
    }
    if names.iter().any(|name| !limits.contains_key(name))
        || unique.iter().any(|name| {
            name != "report.json" && !names.iter().any(|entry| entry.to_lowercase() == *name)
        })
    {
        return Err("ZIP must contain exactly the manifest's audio files".into());
    }
    let mut total = 0_u64;
    for index in 0..archive.len() {
        let entry = archive.by_index(index).map_err(|e| e.to_string())?;
        let limit = limits[entry.name()];
        if entry.size() > limit {
            return Err("ZIP file exceeds the allowed result size".into());
        }
        total = total.checked_add(entry.size()).ok_or_else(invalid)?;
    }
    if total > wave_limit * (manifest.stems.len() as u64 + 1) + MAX_METADATA * 2 {
        return Err("ZIP result exceeds the allowed total size".into());
    }
    cancelled(flag)?;
    let mut owned = OwnedExtraction::create(destination)?;
    for index in 0..archive.len() {
        cancelled(flag)?;
        let mut entry = archive.by_index(index).map_err(|e| e.to_string())?;
        let name = entry.name().to_string();
        let declared = entry.size();
        let mut file = owned.create_file(&name)?;
        copy_bounded(&mut entry, &mut file, declared, limits[&name], flag)?;
        file.sync_all().map_err(|e| e.to_string())?;
    }
    let result = owned.root.join("manifest.json");
    separation::validate_bundle(&result, flag)?;
    cancelled(flag)?;
    owned.retained = true;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::separation::{BundleSource, BundleStem};
    use std::io::Cursor;
    use zip::write::SimpleFileOptions;

    struct Fixture {
        _temporary: tempfile::TempDir,
        root: PathBuf,
        archive: PathBuf,
        files: Vec<(String, Vec<u8>)>,
    }
    impl Fixture {
        fn new() -> Self {
            let temporary = tempfile::Builder::new()
                .prefix("noctave-separation-zip-")
                .tempdir()
                .unwrap();
            let root = temporary.path().to_path_buf();
            let wave = |scale: f32| {
                let mut output = Cursor::new(Vec::new());
                {
                    let mut writer = hound::WavWriter::new(
                        &mut output,
                        hound::WavSpec {
                            channels: 2,
                            sample_rate: 44_100,
                            bits_per_sample: 32,
                            sample_format: hound::SampleFormat::Float,
                        },
                    )
                    .unwrap();
                    for i in 0..32 {
                        writer.write_sample(i as f32 * scale).unwrap();
                        writer.write_sample(-(i as f32) * scale).unwrap();
                    }
                    writer.finalize().unwrap();
                }
                output.into_inner()
            };
            let original = wave(0.02);
            let piano = wave(0.012);
            let residual = wave(0.008);
            let hash = |bytes: &[u8]| {
                use sha2::{Digest, Sha256};
                format!("{:x}", Sha256::digest(bytes))
            };
            let manifest = Manifest {
                schema_version: 1,
                sample_rate: 44_100,
                channels: 2,
                frames: 32,
                source: BundleSource {
                    file: "source.wav".into(),
                    sha256: hash(&original),
                    name: "Example song.wav".into(),
                    original_sha256: String::new(),
                },
                stems: vec![
                    BundleStem {
                        label: "piano".into(),
                        file: "piano.wav".into(),
                        sha256: hash(&piano),
                        role: "estimate".into(),
                        ..Default::default()
                    },
                    BundleStem {
                        label: "residual".into(),
                        file: "residual.wav".into(),
                        sha256: hash(&residual),
                        role: "residual".into(),
                        ..Default::default()
                    },
                ],
            };
            let archive = root.join("result.zip");
            let files = vec![
                (
                    "manifest.json".into(),
                    serde_json::to_vec(&manifest).unwrap(),
                ),
                ("source.wav".into(), original),
                ("piano.wav".into(), piano),
                ("residual.wav".into(), residual),
                ("report.json".into(), b"{}".to_vec()),
            ];
            Self {
                _temporary: temporary,
                root,
                archive,
                files,
            }
        }
        fn write(&self) {
            let mut writer = zip::ZipWriter::new(File::create(&self.archive).unwrap());
            for (name, bytes) in &self.files {
                writer
                    .start_file(
                        name,
                        SimpleFileOptions::default()
                            .compression_method(zip::CompressionMethod::Deflated),
                    )
                    .unwrap();
                writer.write_all(bytes).unwrap();
            }
            writer.finish().unwrap();
        }
        fn destination(&self) -> PathBuf {
            self.root.join("extracted")
        }
        fn extract(&self) -> Result<PathBuf, String> {
            extract_bundle(&self.archive, &self.destination(), &AtomicBool::new(false))
        }
    }

    #[test]
    fn notebook_zip_is_validated_and_archive_stays_unchanged() {
        let fixture = Fixture::new();
        fixture.write();
        let before = separation::file_hash(&fixture.archive).unwrap();
        let manifest = fixture.extract().unwrap();
        assert_eq!(
            manifest,
            fixture
                .destination()
                .join("manifest.json")
                .canonicalize()
                .unwrap()
        );
        assert_eq!(before, separation::file_hash(&fixture.archive).unwrap());
        assert_eq!(
            separation::validate_bundle(&manifest, &AtomicBool::new(false))
                .unwrap()
                .manifest
                .stems
                .len(),
            2
        );
        assert!(fixture.extract().is_err());
        assert!(manifest.is_file());
    }

    #[test]
    fn bounded_zip64_metadata_is_supported() {
        let fixture = Fixture::new();
        fixture.write();
        let mut bytes = fs::read(&fixture.archive).unwrap();
        let eocd = bytes.len() - 22;
        let count = u16_at(&bytes, eocd + 10) as u64;
        let central_size = u32_at(&bytes, eocd + 12) as u64;
        let central_offset = u32_at(&bytes, eocd + 16) as u64;
        let mut extension = Vec::new();
        extension.extend_from_slice(&0x06064b50_u32.to_le_bytes());
        extension.extend_from_slice(&44_u64.to_le_bytes());
        extension.extend_from_slice(&45_u16.to_le_bytes());
        extension.extend_from_slice(&45_u16.to_le_bytes());
        extension.extend_from_slice(&0_u32.to_le_bytes());
        extension.extend_from_slice(&0_u32.to_le_bytes());
        extension.extend_from_slice(&count.to_le_bytes());
        extension.extend_from_slice(&count.to_le_bytes());
        extension.extend_from_slice(&central_size.to_le_bytes());
        extension.extend_from_slice(&central_offset.to_le_bytes());
        extension.extend_from_slice(&0x07064b50_u32.to_le_bytes());
        extension.extend_from_slice(&0_u32.to_le_bytes());
        extension.extend_from_slice(&(eocd as u64).to_le_bytes());
        extension.extend_from_slice(&1_u32.to_le_bytes());
        bytes.splice(eocd..eocd, extension);
        let shifted = eocd + 76;
        bytes[shifted + 8..shifted + 12].fill(0xff);
        bytes[shifted + 12..shifted + 20].fill(0xff);
        fs::write(&fixture.archive, bytes).unwrap();
        assert!(fixture.extract().unwrap().is_file());
    }

    #[test]
    fn schema_two_zip_accepts_five_estimates_and_one_remaining_audio() {
        use crate::separation::SpatialRole;
        use sha2::{Digest, Sha256};
        let mut fixture = Fixture::new();
        let mut manifest: Manifest = serde_json::from_slice(&fixture.files[0].1).unwrap();
        manifest.schema_version = 2;
        let mut cursor = std::io::Cursor::new(Vec::new());
        {
            let mut writer = hound::WavWriter::new(&mut cursor, hound::WavSpec {
                channels: 2, sample_rate: 44_100, bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float,
            }).unwrap();
            for index in 0..32 {
                writer.write_sample(index as f32 * 0.0024_f32).unwrap();
                writer.write_sample(-(index as f32) * 0.0024_f32).unwrap();
            }
            writer.finalize().unwrap();
        }
        let audio = cursor.into_inner();
        fixture.files.retain(|(name, _)| name != "piano.wav");
        let residual = manifest.stems.pop().unwrap();
        manifest.stems.clear();
        for (index, label) in ["piano", "vocal", "strings", "flute", "flute"].into_iter().enumerate() {
            let filename = format!("stream-{index}.wav");
            fixture.files.push((filename.clone(), audio.clone()));
            let mut stem = BundleStem {
                label: label.into(), file: filename,
                sha256: format!("{:x}", Sha256::digest(&audio)),
                role: "estimate".into(), ..Default::default()
            };
            if label == "flute" {
                let left = index == 3;
                stem.instrument = Some(label.into());
                stem.parent = Some(label.into());
                stem.instance_id = Some(format!("flute-{index}"));
                stem.pan = Some(if left { -0.7 } else { 0.7 });
                stem.confidence = Some(0.8);
                stem.spatial_role = Some(if left { SpatialRole::Left } else { SpatialRole::Right });
            }
            manifest.stems.push(stem);
        }
        manifest.stems.push(residual);
        fixture.files[0].1 = serde_json::to_vec(&manifest).unwrap();
        fixture.write();
        let path = fixture.extract().unwrap();
        let bundle = separation::validate_bundle(&path, &AtomicBool::new(false)).unwrap();
        assert_eq!(bundle.manifest.stems.len(), 6);
        assert_eq!(bundle.manifest.stems.iter().filter(|stem| stem.label == "flute").count(), 2);
    }

    #[test]
    fn oversized_manifest_and_excess_entry_counts_are_rejected() {
        let mut fixture = Fixture::new();
        fixture.files[0].1 = vec![b' '; MAX_METADATA as usize + 1];
        fixture.write();
        assert!(fixture.extract().unwrap_err().contains("size"));
        assert!(!fixture.destination().exists());
        let mut fixture = Fixture::new();
        for index in 0..5 {
            fixture
                .files
                .push((format!("extra-{index}.txt"), Vec::new()));
        }
        fixture.write();
        assert!(fixture.extract().unwrap_err().contains("too many"));
        assert!(!fixture.destination().exists());
    }

    #[test]
    fn only_manifest_files_are_accepted_without_path_traversal() {
        for name in [
            "../outside.wav",
            "/outside.wav",
            "C:/outside.wav",
            "folder\\outside.wav",
            "folder/../outside.wav",
            "folder//outside.wav",
            "CON.wav",
            "piano.wav ",
            "run.exe",
            "folder/",
        ] {
            let mut fixture = Fixture::new();
            fixture.files.push((name.into(), b"unexpected".to_vec()));
            fixture.write();
            assert!(fixture.extract().is_err(), "{name}");
            assert!(!fixture.destination().exists(), "{name}");
        }
    }

    #[test]
    fn duplicate_names_are_rejected_before_zip_deduplication() {
        let fixture = Fixture::new();
        fixture.write();
        let mut bytes = fs::read(&fixture.archive).unwrap();
        let eocd = bytes.len() - 22;
        let central_start = u32_at(&bytes, eocd + 16) as usize;
        let first_size = 46
            + usize::from(u16_at(&bytes, central_start + 28))
            + usize::from(u16_at(&bytes, central_start + 30))
            + usize::from(u16_at(&bytes, central_start + 32));
        let duplicate = bytes[central_start..central_start + first_size].to_vec();
        bytes.splice(eocd..eocd, duplicate);
        let shifted = eocd + first_size;
        let old_count = u16_at(&bytes, shifted + 10);
        bytes[shifted + 8..shifted + 10].copy_from_slice(&(old_count + 1).to_le_bytes());
        bytes[shifted + 10..shifted + 12].copy_from_slice(&(old_count + 1).to_le_bytes());
        let size = u32_at(&bytes, shifted + 12) + first_size as u32;
        bytes[shifted + 12..shifted + 16].copy_from_slice(&size.to_le_bytes());
        fs::write(&fixture.archive, bytes).unwrap();
        assert!(fixture.extract().unwrap_err().contains("duplicate"));
        assert!(!fixture.destination().exists());
    }

    #[test]
    fn symlink_audio_is_rejected() {
        let fixture = Fixture::new();
        let mut writer = zip::ZipWriter::new(File::create(&fixture.archive).unwrap());
        for (name, bytes) in &fixture.files {
            if name == "piano.wav" {
                writer
                    .add_symlink(name, "outside.wav", SimpleFileOptions::default())
                    .unwrap();
            } else {
                writer
                    .start_file(name, SimpleFileOptions::default())
                    .unwrap();
                writer.write_all(bytes).unwrap();
            }
        }
        writer.finish().unwrap();
        assert!(fixture.extract().is_err());
        assert!(!fixture.destination().exists());
    }

    #[test]
    fn bad_manifest_and_oversized_declared_audio_fail_without_extraction() {
        let mut fixture = Fixture::new();
        fixture.files[0].1 = b"not JSON".to_vec();
        fixture.write();
        assert!(fixture.extract().is_err());
        assert!(!fixture.destination().exists());
        let fixture = Fixture::new();
        fixture.write();
        let mut bytes = fs::read(&fixture.archive).unwrap();
        let eocd = bytes.len() - 22;
        let mut at = u32_at(&bytes, eocd + 16) as usize;
        for _ in 0..fixture.files.len() {
            let size = 46
                + usize::from(u16_at(&bytes, at + 28))
                + usize::from(u16_at(&bytes, at + 30))
                + usize::from(u16_at(&bytes, at + 32));
            if &bytes[at + 46..at + 46 + usize::from(u16_at(&bytes, at + 28))] == b"piano.wav" {
                bytes[at + 24..at + 28].copy_from_slice(&1_000_000_u32.to_le_bytes());
            }
            at += size;
        }
        fs::write(&fixture.archive, bytes).unwrap();
        assert!(fixture.extract().unwrap_err().contains("size"));
        assert!(!fixture.destination().exists());
    }

    #[test]
    fn checksum_failure_cleans_owned_files_and_preserves_archive() {
        let mut fixture = Fixture::new();
        fixture.files[2].1[70] ^= 1;
        fixture.write();
        let before = separation::file_hash(&fixture.archive).unwrap();
        assert!(fixture.extract().unwrap_err().contains("checksum"));
        assert!(!fixture.destination().exists());
        assert_eq!(before, separation::file_hash(&fixture.archive).unwrap());
    }

    #[test]
    fn cancellation_removes_a_partial_owned_extraction() {
        let fixture = Fixture::new();
        fixture.write();
        assert!(
            extract_bundle(
                &fixture.archive,
                &fixture.destination(),
                &AtomicBool::new(true)
            )
            .is_err()
        );
        assert!(!fixture.destination().exists());
        let flag = AtomicBool::new(false);
        struct CancelAfterRead<'a> {
            flag: &'a AtomicBool,
            bytes: Cursor<Vec<u8>>,
        }
        impl Read for CancelAfterRead<'_> {
            fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
                let n = self.bytes.read(buffer)?;
                self.flag.store(true, Ordering::Relaxed);
                Ok(n)
            }
        }
        {
            let mut owned = OwnedExtraction::create(&fixture.destination()).unwrap();
            let mut output = owned.create_file("nested/partial.wav").unwrap();
            let mut input = CancelAfterRead {
                flag: &flag,
                bytes: Cursor::new(vec![1; 128 * 1024]),
            };
            assert!(
                copy_bounded(&mut input, &mut output, 128 * 1024, 128 * 1024, &flag)
                    .unwrap_err()
                    .contains("cancelled")
            );
            drop(output);
        }
        assert!(!fixture.destination().exists());
    }
}
