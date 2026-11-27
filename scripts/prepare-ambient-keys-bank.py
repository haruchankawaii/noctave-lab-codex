"""Fetch and select the public recordings used by Noctave Ambient Keys."""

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
import tarfile
from urllib.parse import quote
import zipfile

import numpy as np
import soundfile as sf
from scipy.signal import butter, resample_poly, sosfilt


ROOT = Path(__file__).resolve().parents[1]
WORK = ROOT / "target" / "ambient-keys-bank"
VCSL = "c1ea7bcc3c7309650ab0da9d15c9cd1fbc4a4c7e"
E_PIANOS = "8c3e581acda3594b553948ff0222d4f84a698376"
RATE = 44_100
CROSSFADE = 2048
BANK = WORK / "Ambient Keys.pcm"
BANK_INFO = WORK / "ambient-keys-bank.json"
CELESTA = (
    "https://gitlab.com/api/v4/projects/18547990/repository/files/"
    "Samples%2FCelesta%20Tuned%20Denoised%20Mix.sf2/raw?ref=main&lfs=true"
)
PACKS = {
    "celesta.sf2": (CELESTA, "7b1fd51545e232b215895690118a9a88a3615ef5ed65f48d3fe41b5d72febf53"),
    "kalimba.tar.xz": (
        "https://freepats.zenvoid.org/Ethnic/Kalimba/Kalimba-SFZ-20190723.tar.xz",
        "e26a7346c37849f571d28cb97ece8e1e32b8bcddf93866294d1d41fa55014782",
    ),
    "hang.7z": (
        "https://github.com/freepats/hang-D-minor/releases/download/2022-03-30/"
        "Hang-D-minor-SFZ%2BFLAC-20220330.7z?source=noctave-ambient-keys",
        "dea56a898c88b838e37f92967fe0edfe41b1bd2aa16ed9a240e3f44efb525a5c",
    ),
    "glass.7z": (
        "https://freepats.zenvoid.org/ChromaticPercussion/Glass/Glass-SFZ%2BFLAC-20191227.7z",
        "09e79458e42a435df93a554c90f61082270bb3baf5df7051f4dcaf09aaac9b9a",
    ),
    "ep.zip": (
        f"https://codeload.github.com/sfzinstruments/GregSullivan.E-Pianos/zip/{E_PIANOS}",
        "c36a5c9092688b9419d7d3ab330d9b317856c3752c3696bdc7e0b65dd4d79bdf",
    ),
}

PLUCK = "Idiophones/Plucked Idiophones/"
METAL = "Idiophones/Struck Idiophones/"
STRINGS = "Chordophones/Zithers/"
HARP = "Chordophones/Composite Chordophones/"

# Match the recorded fundamentals to MIDI. Several VCSL folders use
# a lower octave convention, and Clavisynth voices its lowest partial two octaves up.
MIDI_OCTAVES = {
    3: 1, 4: 1, 5: 1, 6: 1, 7: 1, 8: 1, 9: 1, 10: 1, 11: 1, 12: 1, 13: 1,
    14: 1, 15: 1, 16: 1, 23: 1, 26: 1, 27: 1, 28: 1, 29: 1, 35: 2, 36: 1,
}


@dataclass(frozen=True)
class Source:
    id: int
    directory: str
    seconds: float
    pattern: str = r".*"
    layers: int = 2
    takes: int = 1
    loop: bool = False
    fixed: dict[str, int] | None = None


# The numeric source IDs are persistent VST parameter values.
VCSL_SOURCES = (
    Source(3, PLUCK + "Kalimba, Kenya", 1.9, takes=2),
    Source(4, PLUCK + "Kalimba, Tanzania", 1.85, takes=2),
    Source(5, PLUCK + "Mbira dzaVadzimu Nyamaropa, Zimbabwe, Low B", 2.15, takes=2),
    Source(6, PLUCK + "Mbira Mavembe (Gandanga), Zimbabwe, Low G", 2.15, takes=2),
    Source(7, PLUCK + "Nyunga Nyunga, Mozambique, Low F", 1.9, takes=2),
    Source(8, METAL + "Vibraphone/Soft Mallets", 3.6),
    Source(9, METAL + "Vibraphone/Hard Mallets", 3.2),
    Source(10, METAL + "Vibraphone/Bowed", 4.0, loop=True),
    Source(11, METAL + "Marimba", 2.25),
    Source(12, METAL + "Xylophone/Medium Mallets", 1.5),
    Source(13, METAL + "Balafon/Traditional Mallet", 1.65),
    Source(14, METAL + "Glockenspiel", 3.15),
    Source(15, METAL + "Tubular Bells 2", 3.9),
    Source(16, METAL + "Hand Chimes", 3.8),
    Source(17, METAL + "Triangles", 3.0, r"Triangle[136]_Hit_v", takes=2,
           fixed={"Triangle1": 72, "Triangle3": 60, "Triangle6": 48}),
    Source(18, METAL + "Triangles", 0.95, r"Triangle[136]_HitM_v", takes=2,
           fixed={"Triangle1": 72, "Triangle3": 60, "Triangle6": 48}),
    Source(19, METAL + "Hand Bells, Nepalese", 2.25, fixed={"HB_1": 48, "HB_2": 60, "HB_3": 72}),
    Source(20, METAL + "Finger Cymbals", 3.2, fixed={"Fing_Cymb": 60}),
    Source(21, METAL + "Bell Tree/Individual", 2.6, fixed={}),
    Source(22, METAL + "Agogo Bells", 1.2, fixed={"Agogo_Low": 52, "Agogo_High": 65}),
    Source(23, "Idiophones/Friction Idiophones/Wine Glasses/Sustains/Fast", 4.8, loop=True),
    Source(25, HARP + "Concert Harp", 3.2),
    Source(26, HARP + "Folk Harp", 2.85),
    Source(27, STRINGS + "Dan Tranh/Normal", 2.35),
    Source(28, STRINGS + "Psaltery, Bowed and Plucked/LongBow", 3.55, loop=True),
    Source(29, STRINGS + "Psaltery, Bowed and Plucked/Pluck", 2.65),
    Source(34, "Electrophones/TX81Z/FM Piano", 2.85, r".*_vl[13]\.wav$"),
    Source(35, "Electrophones/TX81Z/Clavisynth", 1.8, r".*_vl[13]\.wav$"),
    Source(36, STRINGS + "Harpsichord, English/Sustains/Lute", 2.2),
)


def run(*args: str, **options):
    return subprocess.run(args, check=True, **options)


def fetch(url: str, path: Path):
    run("curl.exe" if os.name == "nt" else "curl",
        "--fail", "--location", "--silent", "--show-error",
        "--connect-timeout", "15", "--max-time", "180", "--retry", "2",
        "--output", str(path), url)


def checked_file(url: str, path: Path, expected: str, *, git_blob=False, size=0):
    def valid(candidate):
        if not candidate.is_file():
            return False
        with candidate.open("rb") as data:
            if not git_blob:
                return hashlib.file_digest(data, "sha256").hexdigest() == expected
            actual = candidate.stat().st_size
            if actual != size:
                return False
            digest = hashlib.sha1(f"blob {actual}\0".encode())
            while block := data.read(1024 * 1024):
                digest.update(block)
            return digest.hexdigest() == expected

    if not valid(path):
        temporary = path.with_suffix(".downloading")
        try:
            fetch(url, temporary)
            if not valid(temporary):
                raise ValueError(f"Unexpected checksum for {path.name}")
            temporary.replace(path)
        finally:
            temporary.unlink(missing_ok=True)
    return path


def midi(note):
    match = re.fullmatch(r"([a-g])([#b]?)(-?\d)", note, re.IGNORECASE)
    letter, accidental, octave = match.groups()
    return (12 * (int(octave) + 1) + dict(zip("cdefgab", (0, 2, 4, 5, 7, 9, 11)))[letter.lower()]
            + {"": 0, "#": 1, "b": -1}[accidental.lower()])


def filename_root(name):
    found = re.search(r"(?:^|_)([A-G][#b]?-?\d)(?=_|\.)", name, re.IGNORECASE)
    if found is None:
        raise ValueError(f"Missing MIDI root for {name}")
    return midi(found[1])


def velocity(name):
    # Map recorded dynamics to MIDI velocity bands, based on collection names.
    token = re.search(r"_(?:vl?|v)([1-4])(?:_|\.)", name, re.IGNORECASE)
    if token:
        return {1: 38, 2: 66, 3: 101, 4: 117}[int(token[1])]
    token = re.search(r"_(pp|mp|mf|ff|p|f|soft|med|loud)(?:_|\d|\.)", name, re.IGNORECASE)
    if token:
        return dict(pp=32, p=43, soft=43, mp=56, mf=68, med=68, f=96, loud=103, ff=117)[token[1].lower()]
    return 78


def collect_vcsl():
    catalog_path = WORK / "vcsl.json"
    if not catalog_path.is_file():
        fetch(f"https://api.github.com/repos/sgossner/VCSL/git/trees/{VCSL}?recursive=1", catalog_path)
    catalog = json.loads(catalog_path.read_text(encoding="utf-8"))
    if catalog["sha"] != VCSL or catalog["truncated"]:
        raise ValueError("Invalid VCSL tree")
    folders = defaultdict(list)
    for entry in catalog["tree"]:
        folder, _, name = entry["path"].rpartition("/")
        if entry["type"] == "blob" and name.lower().endswith(".wav"):
            folders[folder].append((entry, name))
    for source in VCSL_SOURCES:
        groups = defaultdict(lambda: defaultdict(list))
        for entry, name in folders[source.directory]:
            if not re.match(source.pattern, name, re.IGNORECASE):
                continue
            root = next((key for label, key in (source.fixed or {}).items() if name.startswith(label)), None)
            if root is None:
                root = filename_root(name) + 12 * MIDI_OCTAVES.get(source.id, 0)
            groups[root][velocity(name)].append(entry)
        if not groups:
            raise ValueError(f"No VCSL recordings available for {source.directory}")
        for root, layers in sorted(groups.items()):
            dynamics = sorted(layers)
            # Keep the true light/hard recordings even when a middle take exists.
            for level in dynamics if len(dynamics) <= source.layers else (dynamics[0], dynamics[-1]):
                for entry in layers[level][:source.takes]:
                    yield source, root, level, entry


def raw_recording(entry):
    name = quote(entry["path"], safe="/")
    return checked_file(f"https://raw.githubusercontent.com/sgossner/VCSL/{VCSL}/{name}",
                        WORK / "vcsl" / (entry["sha"] + ".wav"), entry["sha"],
                        git_blob=True, size=entry["size"])


def fetch_sources(selected):
    (WORK / "vcsl").mkdir(exist_ok=True)
    with ThreadPoolExecutor(max_workers=14) as pool:
        archives = {name: pool.submit(checked_file, url, WORK / name, digest)
                    for name, (url, digest) in PACKS.items()}
        entries = {entry["sha"]: entry for _, _, _, entry in selected}
        for index, _ in enumerate(pool.map(raw_recording, entries.values()), 1):
            if index % 25 == 0 or index == len(entries):
                print(f"VCSL recordings verified: {index}/{len(entries)}", flush=True)
        for name, completed in archives.items():
            completed.result()
            print(f"Verified {name}", flush=True)


@dataclass
class Take:
    root: int
    velocity: int
    audio: np.ndarray
    cents: float = 0.
    loop: tuple[int, int] = (0, 0)


def read_audio(file):
    return sf.read(file, dtype="float32", always_2d=True)


def edit_audio(audio, rate, seconds, *, bowed=False):
    if audio.shape[1] > 2:
        audio = audio[:, :2]
    audio = sosfilt(butter(2, 25., fs=rate, btype="highpass", output="sos"), audio, axis=0)
    block = max(1, rate // 200)
    peaks = np.max(np.abs(audio[:len(audio) // block * block].reshape(-1, block, audio.shape[1])), axis=(1, 2))
    peak = float(peaks.max())
    if peak < 1e-6:
        raise ValueError("Silent recording")
    loud = np.flatnonzero(peaks > peak * (0.015 if bowed else 0.035))
    start = max(0, int(loud[0]) * block - (8 if bowed else 2) * block)
    stop = min(len(audio), start + int(rate * seconds), (int(loud[-1]) + 24) * block)
    audio = audio[start:stop]
    if rate != RATE:
        common = gcd(rate, RATE)
        audio = resample_poly(audio, RATE // common, rate // common, axis=0)
    front = min(len(audio) // 8, int(RATE * 0.002))
    tail = min(len(audio) // 4, int(RATE * (0.16 if bowed else 0.09)))
    audio[:front] *= np.linspace(0., 1., front)[:, None]
    audio[-tail:] *= np.linspace(1., 0., tail)[:, None]
    if audio.shape[1] == 2:
        left, right = audio.T
        if np.max(np.abs(left - right)) < np.max(np.abs(audio)) * 0.012:
            audio = audio.mean(axis=1, keepdims=True)
    return audio.astype(np.float32, copy=False)


def tuned_cents(audio, root, bowed):
    # The file name establishes the note. Measure small deviations in its
    # fundamental instead of tuning a bell to its strongest inharmonic partial.
    segment = audio[int(RATE * (0.32 if bowed else 0.022)):][:RATE]
    expected = 440. * 2. ** ((root - 69) / 12.)
    if len(segment) < 2400:
        return 0.
    mono = segment.mean(axis=1) * np.hanning(len(segment))
    nfft = 1 << (len(segment) * 4 - 1).bit_length()
    spectrum = np.abs(np.fft.rfft(mono, n=nfft))
    center = expected * nfft / RATE
    start = max(2, int(center * 0.951))
    end = max(start + 2, int(center * 1.051) + 1)
    peak = start + spectrum[start:end].argmax()
    if spectrum[peak] < spectrum.max() * 0.035:
        return 0.
    a, b, c = np.log(spectrum[peak - 1:peak + 2] + 1e-20)
    if b <= a or b <= c:
        return 0.
    measured = (peak + 0.5 * (a - c) / (a - 2. * b + c)) * RATE / nfft
    cents = 1200. * np.log2(expected / measured)
    return float(cents) if abs(cents) < 82. else 0.


def sustain_loop(audio, root, cents):
    length = len(audio)
    if length < RATE * 1.18:
        raise ValueError(f"Bowed take for MIDI {root} is too short for a sustain loop")
    f0 = (440. * 2. ** ((root - 69) / 12.)) / 2. ** (cents / 1200.)
    period = RATE / f0
    mono = audio.mean(axis=1)
    span = min(int(RATE * 0.53), length // 4)
    block = RATE // 50
    smooth = np.convolve(np.square(mono[:length // block * block].reshape(-1, block)).mean(axis=1),
                         np.ones(10) / 10, mode="same")
    start = int(np.argmax(smooth) * block - span * 0.38)
    start = min(max(start, int(RATE * 0.23)), length - span - int(RATE * 0.22))
    end = start + int(round(max(2, round(span / period)) * period))
    start_slice = mono[start - CROSSFADE:start]

    def score(shift):
        candidate = mono[end + shift - CROSSFADE:end + shift]
        return float(np.dot(start_slice, candidate) /
                     max(1e-9, np.linalg.norm(start_slice) * np.linalg.norm(candidate)))

    shifts = range(-min(96, max(2, int(period / 2))), min(96, max(2, int(period / 2))) + 1)
    return start, end + max(shifts, key=score)


def read_vcsl(source, root, level, entry):
    audio, rate = read_audio(WORK / "vcsl" / (entry["sha"] + ".wav"))
    audio = edit_audio(audio, rate, source.seconds, bowed=source.loop)
    cents = 0. if source.fixed is not None else tuned_cents(audio, root, source.loop)
    loop = sustain_loop(audio, root, cents) if source.loop else (0, 0)
    return Take(root, level, audio, cents, loop)


def celesta_takes():
    data = (WORK / "celesta.sf2").read_bytes()
    # Read the SF2's RIFF lists and resolve linked left/right sample headers.
    def chunks(start, limit):
        while start + 8 <= limit:
            tag, size = struct.unpack_from("<4sI", data, start)
            if start + 8 + size > limit:
                raise ValueError("Truncated Celesta SoundFont")
            yield tag, start + 8, size
            start += 8 + size + size % 2

    tables = {}
    for tag, start, size in chunks(12, len(data)):
        if tag == b"LIST" and data[start:start + 4] in (b"sdta", b"pdta"):
            tables.update({tag: (offset, size) for tag, offset, size in chunks(start + 4, start + size)})
    offset, size = tables[b"smpl"]
    pcm = np.frombuffer(data, "<i2", count=size // 2, offset=offset)
    offset, size = tables[b"shdr"]
    headers = list(struct.iter_unpack("<20sIIIIIBbHH", data[offset:offset + size]))
    for name, start, stop, _, _, rate, root, cents, pair, kind in headers[:-1]:
        if kind != 4 or not re.match(rb"^[A-G]#?\d rr\d+L\0", name) or not 60 <= root <= 108:
            continue
        _, right_start, right_stop, _, _, right_rate, right_root, _, _, right_kind = headers[pair]
        if right_kind != 2 or rate != right_rate or root != right_root:
            raise ValueError(f"Invalid right channel for {name!r}")
        length = min(stop - start, right_stop - right_start, int(rate * 3.9))
        signal = np.column_stack((pcm[start:start + length], pcm[right_start:right_start + length])) / 32768.
        yield Take(root, 80, edit_audio(signal, rate, 3.8), float(cents))


def sfz_regions(text):
    scope = {"global": {}, "master": {}, "group": {}}
    tags = re.split(r"<(\w+)>", re.sub(r"(?m)//.*$", "", text))
    for section, body in zip(tags[1::2], tags[2::2]):
        fields = dict(re.findall(r"\b(\w+)=([^\s]+)", body))
        if section in scope:
            scope[section] = fields
            if section == "global":
                scope["master"] = {}
            if section in ("global", "master"):
                scope["group"] = {}
        if section == "region":
            yield scope["global"] | scope["master"] | scope["group"] | fields


def decode_sfz(text, read_sample, seconds, takes=1, *, electric=False):
    counts = defaultdict(int)
    already_read = set()
    for zone in sfz_regions(text):
        if zone.get("trigger", "attack") != "attack":
            continue
        name = zone["sample"].replace("\\", "/").replace("$EXT", "flac").rsplit("/", 1)[-1]
        key = int(zone["pitch_keycenter"] if "pitch_keycenter" in zone else zone["key"])
        low, high = int(zone.get("lovel", 1)), int(zone.get("hivel", 127))
        velocity = (low + high) // 2 if electric else 80
        group = (key, velocity)
        if counts[group] >= takes or name in already_read:
            continue
        audio, rate = read_sample(name)
        audio = audio[int(zone.get("offset", "0")):]
        audio = edit_audio(audio, rate, seconds)
        counts[group] += 1
        already_read.add(name)
        yield Take(key, velocity, audio, float(zone.get("tune", "0")))


def kalimba_takes():
    with tarfile.open(WORK / "kalimba.tar.xz") as archive:
        members = archive.getmembers()
        patches = [item for item in members if item.isfile() and item.name.endswith(".sfz")]
        patch = min(patches, key=lambda item: len(item.name))
        audio_members = {Path(item.name).name: item for item in members if item.isfile() and item.name.endswith(".wav")}
        def read_sample(name):
            return read_audio(io.BytesIO(archive.extractfile(audio_members[name]).read()))
        yield from decode_sfz(archive.extractfile(patch).read().decode("utf-8-sig"), read_sample, 2.0, 3)


def sevenzip_sfz(name, seconds, takes):
    # Windows bsdtar handles the upstream 7z archives. Extract only enumerated
    # audio and SFZ paths into the local preparation cache.
    archive = WORK / name
    listing = run("tar", "-tf", str(archive), capture_output=True, text=True).stdout.splitlines()
    members = [item for item in listing if item.endswith((".flac", ".sfz"))]
    if not all(re.fullmatch(r"[\w .+#/-]+", item) and not item.startswith(("/", "-"))
               and ".." not in item.split("/") for item in members):
        raise ValueError(f"Unexpected source archive paths in {name}")
    dest = WORK / archive.stem
    dest.mkdir(exist_ok=True)
    if not all((dest / item).is_file() for item in members):
        run("tar", "-xf", str(archive), "-C", str(dest), "--", *members)
    patches = [item for item in members if item.endswith(".sfz")]
    audio_members = {Path(item).name: dest / item for item in members if item.endswith(".flac")}
    yield from decode_sfz((dest / min(patches, key=len)).read_text(encoding="utf-8-sig"),
                          lambda name: read_audio(audio_members[name]), seconds, takes)


def electric_takes(folder, seconds):
    with zipfile.ZipFile(WORK / "ep.zip") as archive:
        prefix = f"GregSullivan.E-Pianos-{E_PIANOS}/{folder}/"
        patch = archive.read(prefix + folder + ".sfz").decode("utf-8-sig")
        def read_sample(name):
            return read_audio(io.BytesIO(archive.read(prefix + "Samples/" + name)))
        yield from decode_sfz(patch, read_sample, seconds, electric=True)


def build_bank(selected, build_id):
    groups = defaultdict(list)
    for source, root, level, entry in selected:
        groups[source.id].append((source, root, level, entry))
    extras = {
        1: (celesta_takes, False),
        2: (kalimba_takes, False),
        24: (lambda: sevenzip_sfz("glass.7z", 2.65, 2), False),
        30: (lambda: sevenzip_sfz("hang.7z", 3.0, 3), True),
        31: (lambda: electric_takes("Pianet T", 2.9), False),
        32: (lambda: electric_takes("Wurlitzer EP200", 3.0), False),
        33: (lambda: electric_takes("CP80", 3.2), False),
    }
    # Keep a rolling payload on disk instead of assembling the full sample bank in RAM.
    records, source_info = [], {}
    payload = WORK / "audio.payload"
    temporary = BANK.with_suffix(".pending")
    offset = 0
    try:
        with payload.open("wb") as output:
            for identifier in range(1, 37):
                if identifier in extras:
                    reader, natural_scale = extras[identifier]
                    fixed = False
                    source_takes = list(reader())
                else:
                    source = groups[identifier][0][0]
                    fixed, natural_scale = source.fixed is not None, False
                    source_takes = [read_vcsl(*row) for row in groups[identifier]]
                if not source_takes:
                    raise ValueError(f"Sample source {identifier} is empty")
                source_peak = np.percentile([np.max(np.abs(take.audio)) for take in source_takes], 89)
                gain = 0.59 / max(0.0005, float(source_peak))
                for take in sorted(source_takes, key=lambda take: (take.root, take.velocity)):
                    channels = take.audio.shape[1]
                    flags = (channels - 1) | (int(fixed) << 1) | (int(natural_scale) << 2)
                    pcm = np.round(np.clip(take.audio * gain, -0.91, 0.91) * 32767).astype("<i2")
                    records.append(struct.pack("<BBBBIIfII", identifier, take.root, take.velocity,
                                               flags, offset, len(pcm), 2. ** (take.cents / 1200.), *take.loop))
                    output.write(pcm.tobytes())
                    offset += pcm.nbytes
                source_info[identifier] = {
                    "takes": len(source_takes),
                    "roots": sorted({take.root for take in source_takes}),
                    "loops": sum(take.loop != (0, 0) for take in source_takes),
                }
                print(f"Prepared source {identifier}: {len(source_takes)} recordings", flush=True)
        with temporary.open("wb") as output, payload.open("rb") as data:
            output.write(struct.pack("<8sII", b"NCTKEY01", RATE, len(records)))
            output.writelines(records)
            shutil.copyfileobj(data, output, 1024 * 1024)
        temporary.replace(BANK)
        BANK_INFO.write_text(json.dumps({
            "build": build_id, "bytes": BANK.stat().st_size, "takes": len(records), "sources": source_info,
        }, indent=2) + "\n", encoding="utf-8")
        print(f"{len(records)} recordings, {BANK.stat().st_size / (1024 ** 2):.1f} MiB", flush=True)
    finally:
        payload.unlink(missing_ok=True)
        temporary.unlink(missing_ok=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--fetch-only", action="store_true")
    args = parser.parse_args()
    WORK.mkdir(parents=True, exist_ok=True)
    build_id = hashlib.sha256(Path(__file__).read_bytes()).hexdigest()
    if not args.fetch_only and BANK.is_file() and BANK_INFO.is_file():
        cached = json.loads(BANK_INFO.read_text(encoding="utf-8"))
        if cached["build"] == build_id and cached["bytes"] == BANK.stat().st_size:
            print(f"Using {cached['takes']} verified Ambient Keys recordings")
            return
    selected = list(collect_vcsl())
    fetch_sources(selected)
    if not args.fetch_only:
        build_bank(selected, build_id)


if __name__ == "__main__":
    main()
