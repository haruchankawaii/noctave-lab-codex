"""Build the Noctave Strings PCM bank from selected CC0 recordings."""

import argparse
from collections import defaultdict
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass
import hashlib
import io
import json
from math import gcd
import os
from pathlib import Path
import re
import shutil
import struct
import subprocess
from urllib.parse import quote
import zipfile

import numpy as np
from scipy.signal import butter, resample_poly, sosfilt
import soundfile as sf


ROOT = Path(__file__).resolve().parents[1]
WORK = ROOT / "target/strings-bank"
BANK = WORK / "Strings.pcm"
METADATA = WORK / "strings-bank.json"
VSCO_REV = "440300901dfe9275fd84e0b7763af1f8443ae62e"
CELLO_REV = "6fd75fbfc1dbb3109bf26220ba1adea46188a18b"
CELLO_SUM = "0d086c6f4a2542fa067d0334da7ac9573905c9919d00d2366a16794f57c02290"
RATE = 44_100
FADE = 2048


@dataclass(frozen=True)
class Style:
    id: int
    folder: str
    seconds: float
    loop: bool = False
    fixed: bool = False


# These IDs are the stored sample map shared with patch.rs.
VSCO = (
    Style(1, "Solo Violin/Arco Vib", 3.8, True),
    Style(2, "Solo Violin/spic", 0.92),
    Style(3, "Solo Violin/Pizz", 1.32),
    Style(4, "Solo Violin/Trem", 3.40, True),
    Style(8, "Violin Section/susVib", 3.70, True),
    Style(9, "Violin Section/Spic", 0.98),
    Style(10, "Violin Section/Pizz", 1.24),
    Style(11, "Violin Section/Trem", 3.40, True),
    Style(12, "Viola Section/susvib", 3.70, True),
    Style(13, "Viola Section/spic", 0.9),
    Style(14, "Viola Section/pizz", 1.4),
    Style(15, "Viola Section/trem", 3.50, True),
    Style(16, "Cello Section/susvib", 3.85, True),
    Style(17, "Cello Section/spic", 1.08),
    Style(18, "Cello Section/pizzT", 1.66),
    Style(19, "Cello Section/trem", 3.65, True),
    Style(20, "Solo Contrabass/SusNV", 3.65, True),
    Style(21, "Solo Contrabass/SusVib", 3.60, True),
    Style(22, "Solo Contrabass/Spic", 1.04),
    Style(23, "Solo Contrabass/Pizz", 1.78),
    Style(24, "Solo Contrabass/Trem", 3.45, True),
)
CELLO = (
    Style(5, "sus", 3.55, True),
    Style(6, "staccato", 0.93),
    Style(7, "pizzcato", 1.45),
    Style(25, "noises", 3.80, fixed=True),
    Style(26, "noises", 1.30, fixed=True),
)
STYLES = {style.id: style for style in (*VSCO, *CELLO)}


def fetch(url, target):
    curl = "curl.exe" if os.name == "nt" else "curl"
    subprocess.run([curl, "--silent", "--show-error", "--fail", "--location", "--retry", "2",
                    "--connect-timeout", "15", "--max-time", "200", "--output", str(target), url],
                   check=True)


def fetch_checked(url, target, algorithm, digest, blob_length=None):
    def matches(file):
        if not file.is_file() or (blob_length is not None and file.stat().st_size != blob_length):
            return False
        with file.open("rb") as data:
            hasher = hashlib.new(algorithm)
            if blob_length is not None:
                hasher.update(f"blob {blob_length}\0".encode())
            while block := data.read(1024 * 1024):
                hasher.update(block)
        return hasher.hexdigest() == digest

    if not matches(target):
        temporary = target.with_suffix(".download")
        try:
            fetch(url, temporary)
            if not matches(temporary):
                raise ValueError(f"Wrong checksum for {target.name}")
            temporary.replace(target)
        finally:
            temporary.unlink(missing_ok=True)
    return target


def root_note(text):
    match = re.fullmatch(r"([A-G])([#b]?)(-?\d)", text, re.IGNORECASE)
    pitch, accidental, octave = match.groups()
    # Both source collections label their actual middle C as C3.
    pitches = {"c": 0, "d": 2, "e": 4, "f": 5, "g": 7, "a": 9, "b": 11}
    return 12 * (int(octave) + 2) + pitches[pitch.lower()] + {"#": 1, "b": -1, "": 0}[accidental.lower()]


def vsco_entries():
    path = WORK / "vsco.json"
    if not path.is_file():
        fetch(f"https://api.github.com/repos/sgossner/VSCO-2-CE/git/trees/{VSCO_REV}?recursive=1", path)
    catalog = json.loads(path.read_text(encoding="utf-8"))
    if catalog["sha"] != VSCO_REV or catalog["truncated"]:
        raise ValueError("Unexpected VSCO sample tree")
    folders = {f"Strings/{style.folder}": style.id for style in VSCO}
    for row in catalog["tree"]:
        folder, _, name = row["path"].rpartition("/")
        if folder not in folders or row["type"] != "blob" or not name.lower().endswith(".wav"):
            continue
        note = re.search(r"_([A-G][#b]?-?\d)_", name, re.IGNORECASE)
        level = re.search(r"_(v[1-3]|p|mf|f)(?:_|\.)", name, re.IGNORECASE)
        midi = root_note(note[1])
        velocity = {"v1": 35, "v2": 108, "v3": 118, "p": 32, "mf": 76, "f": 117}[level[1].lower()]
        yield folders[folder], midi, velocity, row


def download(entries):
    (WORK / "vsco").mkdir(exist_ok=True)

    def recording(entry):
        url = f"https://raw.githubusercontent.com/sgossner/VSCO-2-CE/{VSCO_REV}/{quote(entry['path'])}"
        return fetch_checked(url, WORK / "vsco" / (entry["sha"] + ".wav"),
                             "sha1", entry["sha"], entry["size"])

    files = {entry["sha"]: entry for _, _, _, entry in entries}
    with ThreadPoolExecutor(max_workers=16) as pool:
        cello = pool.submit(fetch_checked,
                           f"https://codeload.github.com/sfzinstruments/karoryfer-bigcat.cello/zip/{CELLO_REV[:7]}",
                           WORK / "cello.zip", "sha256", CELLO_SUM)
        for index, _ in enumerate(pool.map(recording, files.values()), 1):
            if index % 50 == 0 or index == len(files):
                print(f"Verified VSCO recordings: {index}/{len(files)}", flush=True)
        cello.result()
        print("Verified Karoryfer × Bigcat Cello archive", flush=True)


def cello_entries(archive):
    folders = {style.folder: style.id for style in CELLO if not style.fixed}
    for path in archive.namelist():
        folder, _, name = path.rpartition("/")
        if "/Samples/" not in folder or not name.lower().endswith(".wav"):
            continue
        folder = folder.rsplit("/", 1)[-1]
        stem = Path(name).stem
        if folder == "noises":
            if stem.endswith("_harmonics"):
                note = root_note(stem.split("_")[0])
                yield 25, note, 83, path
            elif stem.startswith("stuk") and stem[4:].isdigit():
                yield 26, 60, 84, path
            continue
        parts = stem.split("_")
        if folder in folders and re.fullmatch(r"[A-G][#b]?\d", parts[0], re.I):
            root = root_note(parts[0])
            if folder == "sus" and parts[1] not in ("p", "f"):
                continue
            level = {"p": 32, "mp": 60, "mf": 86, "f": 118}.get(parts[1], 78)
            yield folders[folder], root, level, path


def read_takes(entries, archive):
    groups = defaultdict(list)
    for style, root, velocity, row in entries:
        groups[style].append((root, velocity, WORK / "vsco" / (row["sha"] + ".wav")))
    for style, root, velocity, member in cello_entries(archive):
        groups[style].append((root, velocity, member))
    for identifier, style in sorted(STYLES.items()):
        items = groups[identifier]
        if not items:
            raise ValueError(f"No recordings found for {style.folder}")
        yield style, items


@dataclass
class Take:
    root: int
    velocity: int
    audio: np.ndarray
    tune: float
    start: int
    end: int
    level: float


def prepare(style, root, velocity, path, archive):
    source = path if isinstance(path, Path) else io.BytesIO(archive.read(path))
    audio, rate = sf.read(source, dtype="float32", always_2d=True)
    audio = sosfilt(butter(2, 24., btype="highpass", fs=rate, output="sos"), audio[:, :2], axis=0)
    block = rate // 200
    power = np.mean(audio[:len(audio) // block * block].reshape(-1, block, audio.shape[1]) ** 2, axis=(1, 2))
    threshold = power.max() * (0.0016 if style.loop else 0.0012)
    active = np.flatnonzero(power > threshold)
    if not active.size or threshold < 1e-11:
        raise ValueError(f"Recording is silent: {path}")
    preroll = 3 if style.loop else 2
    first = max(0, int(active[0]) - preroll) * block
    last = min(len(audio), first + round(rate * style.seconds), (int(active[-1]) + 18) * block)
    audio = audio[first:last]
    if rate != RATE:
        common = gcd(rate, RATE)
        audio = resample_poly(audio, RATE // common, rate // common, axis=0)
    fade_in = min(len(audio) // 10, int(RATE * 0.003))
    fade_out = min(len(audio) // 6, int(RATE * (0.135 if style.loop else 0.07)))
    audio[:fade_in] *= np.linspace(0., 1., fade_in)[:, None]
    audio[-fade_out:] *= np.linspace(1., 0., fade_out)[:, None]
    audio = audio.astype(np.float32, copy=False)
    if audio.shape[1] == 2 and np.max(np.abs(audio[:, 1] - audio[:, 0])) < np.max(np.abs(audio)) * 0.012:
        audio = audio.mean(axis=1, keepdims=True)
    mono = audio.mean(axis=1)
    expected_hz = 440. * 2. ** ((root - 69) / 12.)
    tune = 1. if style.fixed else pitch_correction(mono, expected_hz, style.loop)
    start, end = sustain_loop(mono, expected_hz / tune) if style.loop else (0, 0)
    if style.loop:
        body = audio[start:end]
    else:
        body = audio[:int(RATE * 0.21)]
    loudness = float(np.sqrt(np.mean(body ** 2)))
    return Take(root, velocity, audio, tune, start, end, loudness)


def pitch_correction(mono, expected, sustained):
    start = int(RATE * (0.28 if sustained else 0.019))
    signal = mono[start:start + (RATE if sustained else int(RATE * 0.33))]
    if len(signal) < 1200:
        return 1.
    nfft = 1 << (4 * len(signal) - 1).bit_length()
    spectrum = np.abs(np.fft.rfft(signal * np.hanning(len(signal)), n=nfft))
    candidates = []
    for harmonic in (1, 2, 3, 4):
        center = expected * harmonic * nfft / RATE
        low, high = max(2, int(center * .964)), int(center * 1.037) + 2
        if high >= len(spectrum):
            break
        peak = low + int(spectrum[low:high].argmax())
        a, b, c = np.log(spectrum[peak - 1:peak + 2] + 1e-20)
        if b <= a or b <= c or spectrum[peak] < spectrum.max() * 0.03:
            continue
        ratio = center / (peak + 0.5 * (a - c) / (a - 2. * b + c))
        if .967 <= ratio <= 1.034:
            weight = spectrum[peak] / harmonic ** .65
            candidates.append((ratio, weight))
    if not candidates:
        return 1.
    anchor = max(candidates, key=lambda candidate: candidate[1])[0]
    stable = [(value, weight) for value, weight in candidates if abs(value - anchor) < 0.008]
    return sum(value * weight for value, weight in stable) / sum(weight for _, weight in stable)


def sustain_loop(mono, frequency):
    length = len(mono)
    if length < int(RATE * 0.45):
        raise ValueError("Sustain recording is too short to loop")
    period = RATE / frequency
    block = RATE // 50
    envelope = np.mean(mono[:length // block * block].reshape(-1, block) ** 2, axis=1)
    window = np.convolve(envelope, np.ones(12) / 12, mode="same")
    span = int(min(RATE * 1.2, length * 0.48))
    earliest = max(FADE + 256, int(min(RATE * .58, length * .24)))
    latest = length - span - max(256, int(RATE * .13))
    start = int((np.argmax(window) * block) - span * 0.4)
    start = min(max(earliest, start), latest)
    end = start + round(max(2, round(span / period)) * period)
    lead = mono[start - FADE:start]
    energy = float(np.dot(lead, lead))

    def match(shift):
        tail = mono[end + shift - FADE:end + shift]
        strength = float(np.dot(tail, tail))
        # Compare both phase and bow energy over the entire overlap.
        return (2. * np.dot(lead, tail)) / max(1e-9, energy + strength)

    pad = max(2, min(int(period // 2), length - end - 3, 160))
    return start, end + max(range(-pad, pad + 1), key=match)


def calibrated_gains(takes, sustained):
    # Preserve variation at a given dynamic. Calibrate the quiet-to-loud
    # spread across source libraries so CC1 remains consistent between patches.
    by_level = defaultdict(list)
    for take in takes:
        by_level[take.velocity].append(take.level)
    result = {}
    for velocity, levels in by_level.items():
        target = (0.095 + 0.12 * velocity / 127) if sustained else (0.105 + 0.12 * velocity / 127)
        result[velocity] = min(9., target / max(.002, float(np.median(levels))))
    return result


def build(entries, build_id):
    data_file = WORK / "strings.payload"
    pending = WORK / "Strings.pending"
    records = []
    metadata = {}
    offset = 0
    try:
        with zipfile.ZipFile(WORK / "cello.zip") as archive, data_file.open("wb") as payload:
            for style, paths in read_takes(entries, archive):
                takes = [prepare(style, root, level, path, archive) for root, level, path in paths]
                gains = calibrated_gains(takes, style.loop)
                for take in sorted(takes, key=lambda t: (t.root, t.velocity)):
                    peak = float(np.max(np.abs(take.audio)))
                    gain = min(gains[take.velocity], 0.94 / max(1e-6, peak))
                    pcm = np.rint(take.audio * (32_767 * gain)).astype("<i2")
                    flags = (pcm.shape[1] - 1) | (int(style.fixed) << 1)
                    records.append(struct.pack("<BBBBIIfII", style.id, take.root, take.velocity,
                                               flags, offset, len(pcm), take.tune, take.start, take.end))
                    payload.write(pcm.tobytes())
                    offset += pcm.nbytes
                print(f"Prepared {style.id:2} {style.folder}: {len(takes)} recordings", flush=True)
                metadata[style.id] = {"recordings": len(takes), "loops": sum(t.end != 0 for t in takes),
                                      "roots": sorted({take.root for take in takes})}
        with pending.open("wb") as output, data_file.open("rb") as audio:
            output.write(struct.pack("<8sII", b"NCTSTR01", RATE, len(records)))
            output.writelines(records)
            shutil.copyfileobj(audio, output, length=1024 * 1024)
        pending.replace(BANK)
        METADATA.write_text(json.dumps({"build": build_id, "bytes": BANK.stat().st_size,
                                        "recordings": len(records), "sources": metadata}, indent=2) + "\n",
                            encoding="utf-8")
        print(f"{len(records)} selected recordings, {BANK.stat().st_size / 2**20:.1f} MiB", flush=True)
    finally:
        data_file.unlink(missing_ok=True)
        pending.unlink(missing_ok=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--fetch-only", action="store_true")
    args = parser.parse_args()
    WORK.mkdir(parents=True, exist_ok=True)
    build_id = hashlib.sha256(Path(__file__).read_bytes()).hexdigest()
    if not args.fetch_only and METADATA.is_file() and BANK.is_file():
        metadata = json.loads(METADATA.read_text(encoding="utf-8"))
        if metadata["build"] == build_id and metadata["bytes"] == BANK.stat().st_size:
            print(f"Using {metadata['recordings']} verified Strings recordings")
            return
    entries = list(vsco_entries())
    download(entries)
    if not args.fetch_only:
        build(entries, build_id)


if __name__ == "__main__":
    main()
