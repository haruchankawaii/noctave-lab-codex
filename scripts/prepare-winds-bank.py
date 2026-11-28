"""Assemble the Noctave Winds PCM resource from pinned CC0 recordings."""

import argparse
from collections import Counter, defaultdict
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
from scipy.signal import butter, correlate, resample_poly, sosfilt
import soundfile as sf


WORK = Path(__file__).resolve().parents[1] / "target/winds-bank"
BANK = WORK / "Winds.pcm"
MANIFEST = WORK / "winds-bank.json"
RATE = 44_100
OVERLAP = 2048
REPOS = {
    "vsco": ("sgossner/VSCO-2-CE", "440300901dfe9275fd84e0b7763af1f8443ae62e"),
    "vcsl": ("sgossner/VCSL", "c1ea7bcc3c7309650ab0da9d15c9cd1fbc4a4c7e"),
}
ARCHIVES = {
    "war-tuba": (
        "https://github.com/sfzinstruments/karoryfer.war-tuba/releases/download/v1.002/Karoryfer_War_Tuba_v1002.zip",
        "4f0b065c18b89111df4281df34c5120cd2d5b9a0c6b316835ec08d7891fd88d9",
    ),
    "weresax": (
        "https://codeload.github.com/sfzinstruments/karoryfer.weresax/zip/a4d756b21d2a573aca0d840cce7e71ba5effd4c6",
        "9176013e04c34e3363c1b25e323377c36626a0638f94f5a87e6f53b0579daef1",
    ),
}


@dataclass(frozen=True)
class Style:
    directory: str
    kind: str

    @property
    def loop(self):
        return self.kind in ("long", "vib")


EDGE = "Aerophones/Edge-blown Aerophones"
REED = "Aerophones/Reed Aerophones"
FREE = "Aerophones/Free Aerophones/Harmonica-Hohner-Super64/Sustains"
STYLES = {
    1: Style("Woodwinds/Flute/susNV", "long"),
    2: Style("Woodwinds/Flute/stac", "short"),
    3: Style("Woodwinds/Flute/susvib", "vib"),
    4: Style("Woodwinds/Piccolo/Sus", "long"),
    5: Style("Woodwinds/Piccolo/Stac", "short"),
    6: Style("Woodwinds/Clarinet/susLong", "long"),
    7: Style("Woodwinds/Clarinet/stac", "short"),
    8: Style("Woodwinds/Oboe/Sus", "long"),
    9: Style("Woodwinds/Oboe/Stacc", "short"),
    10: Style("Woodwinds/Oboe/Vib", "vib"),
    11: Style("Woodwinds/Bassoon/sus", "long"),
    12: Style("Woodwinds/Bassoon/stac", "short"),
    13: Style("Woodwinds/Bassoon/vib", "vib"),
    14: Style("Brass/F Horn/sus", "long"),
    15: Style("Brass/F Horn/stac", "short"),
    16: Style("Brass/F Horn/mute", "long"),
    17: Style("Brass/Trumpet/sus", "long"),
    18: Style("Brass/Trumpet/stac", "short"),
    19: Style("Brass/Trumpet/susvib", "vib"),
    20: Style("Brass/Trumpet/straightM-sus", "long"),
    21: Style("Brass/Trumpet/harmonM-sus", "long"),
    22: Style("Brass/Tenor Trombone/sus", "long"),
    23: Style("Brass/Tenor Trombone/stac", "short"),
    24: Style("Brass/Tenor Trombone/vib", "vib"),
    25: Style("Brass/OldTrombone/Sustain", "long"),
    26: Style("Brass/OldTrombone/Short", "short"),
    27: Style("Brass/OldTrombone/Vibrato", "vib"),
    28: Style("Brass/OldTrombone/Fall", "fall"),
    29: Style("Brass/OldTrombone/Buzz", "short"),
    30: Style("Brass/Tuba/sus", "long"),
    31: Style("Brass/Tuba/stac", "short"),
    32: Style(f"{EDGE}/Baroque Soprano Recorder/Sustain", "long"),
    33: Style(f"{EDGE}/Baroque Soprano Recorder/Staccato", "short"),
    34: Style(f"{EDGE}/Baroque Alto Recorder/Sustain", "long"),
    35: Style(f"{EDGE}/Baroque Alto Recorder/Staccato", "short"),
    36: Style(f"{EDGE}/Baroque Alto Recorder/SusVib", "vib"),
    37: Style(f"{EDGE}/Baroque Tenor Recorder/Sustain", "long"),
    38: Style(f"{EDGE}/Baroque Tenor Recorder/Staccato", "short"),
    39: Style(f"{EDGE}/Baroque Tenor Recorder/SusVib", "vib"),
    40: Style(f"{EDGE}/Baroque Bass Recorder/Sustain", "long"),
    41: Style(f"{EDGE}/Baroque Bass Recorder/Staccato", "short"),
    42: Style(f"{EDGE}/Baroque Bass Recorder/SusVib", "vib"),
    43: Style(f"{EDGE}/Ocarina, Typical/Sustains/Sus", "long"),
    44: Style(f"{EDGE}/Ocarina, Typical/Sustains/SusVib", "vib"),
    45: Style(f"{EDGE}/Ocarina, Small/Sustain", "long"),
    46: Style(f"{EDGE}/Ocarina, Small/Staccato", "short"),
    47: Style(f"{REED}/Tenor Saxophone/Non-Vibrato", "long"),
    48: Style(f"{REED}/Tenor Saxophone/Staccato", "short"),
    49: Style(f"{REED}/Tenor Saxophone/Vibrato", "vib"),
    50: Style(f"{REED}/Saxello/Non-Vibrato", "long"),
    51: Style(f"{REED}/Saxello/Staccato", "short"),
    52: Style(f"{REED}/Saxello/Vibrato", "vib"),
    53: Style(f"{FREE}/Normal", "long"),
    54: Style(f"{FREE}/Accented", "short"),
    55: Style(f"{FREE}/Vib", "vib"),
    56: Style("war-tuba/sustain", "long"),
    57: Style("war-tuba/staccato", "short"),
    58: Style("war-tuba/staccatissimo", "short"),
    59: Style("weresax/alto", "long"),
    60: Style("Woodwinds/Flute/expvib", "vib"),
}
FOLDERS = {style.directory: identifier for identifier, style in STYLES.items()}
NOTE = re.compile(r"(?:^|_)([a-g])([#b]?)(-?\d)(?=_|\.|$)", re.I)
DYNAMIC = re.compile(r"_(?:vl?)([1-4])(?=_|\.)", re.I)
ROUND = re.compile(r"_(?:rr|var)?([0-9]+)(?=_|\.|$)", re.I)
OMIT_TUBA_TAKES = {"f2_s_vl1_rr1_cnd.wav", "eb1_ss_vl1_rr1_cnd.wav"}


@dataclass(frozen=True)
class Recording:
    root: int
    velocity: int
    variation: int
    path: str
    sha: str = ""
    size: int = 0


def fetch(url, path):
    subprocess.run([
        "curl.exe" if os.name == "nt" else "curl", "--silent", "--show-error",
        "--fail", "--location", "--retry", "2", "--connect-timeout", "16", "--max-time", "240",
        "--output", str(path), url,
    ], check=True)


def fetch_checked(url, path, expected, size=None):
    def valid(candidate):
        if not candidate.is_file() or (size is not None and candidate.stat().st_size != size):
            return False
        digest = hashlib.sha256() if size is None else hashlib.sha1(f"blob {size}\0".encode())
        with candidate.open("rb") as stream:
            while block := stream.read(2**20):
                digest.update(block)
        return digest.hexdigest() == expected

    if not valid(path):
        pending = path.with_suffix(".download")
        try:
            fetch(url, pending)
            if not valid(pending):
                raise ValueError(f"Checksum mismatch for {url}")
            pending.replace(path)
        finally:
            pending.unlink(missing_ok=True)


def catalog(name):
    repo, rev = REPOS[name]
    path = WORK / f"{name}.json"
    if not path.is_file():
        fetch(f"https://api.github.com/repos/{repo}/git/trees/{rev}?recursive=1", path)
    data = json.loads(path.read_text(encoding="utf-8-sig"))
    if data["sha"] != rev or data["truncated"]:
        raise ValueError(f"Incomplete or unpinned recording catalog: {name}")
    return data["tree"]


def midi_note(note, accidental, octave):
    pitch = {"c": 0, "d": 2, "e": 4, "f": 5, "g": 7, "a": 9, "b": 11}[note.lower()]
    return 12 * (int(octave) + 2) + pitch + {"#": 1, "b": -1, "": 0}[accidental.lower()]


def select(records, style, archive=False):
    groups = defaultdict(list)
    for record in records:
        groups[record.root].append(record)
    for root in sorted(groups):
        by_level = defaultdict(list)
        for record in groups[root]:
            by_level[record.velocity].append(record)
        levels = sorted(by_level)
        if len(levels) > 2:
            levels = [levels[0], levels[-1]] if style.kind != "short" or len(groups) > 13 else [
                levels[0], levels[len(levels) // 2], levels[-1],
            ]
        for level in levels:
            rr = 2 if style.kind == "short" and len(groups) <= 18 else 1
            if archive and style.kind == "short":
                rr = 3 if style.directory.endswith("/staccatissimo") else 2
            yield from sorted(by_level[level], key=lambda row: (row.variation, row.path))[:rr]


def versilian_entries():
    groups = defaultdict(list)
    for library in REPOS:
        for row in catalog(library):
            folder, _, file = row["path"].rpartition("/")
            if folder not in FOLDERS or row["type"] != "blob" or not file.lower().endswith(".wav"):
                continue
            note = NOTE.search(file)
            dynamic = DYNAMIC.search(file)
            if note is None:
                continue
            # Original Old Trombone also has special crescendos and extended takes.
            if FOLDERS[folder] == 25 and dynamic is None:
                continue
            variation = ROUND.search(file, (dynamic or note).end())
            root = midi_note(*note.groups())
            # Both selected clarinet sustains labeled F-sharp sound one semitone lower.
            if FOLDERS[folder] == 6 and root == 90:
                root = 89
            velocity = [34, 76, 112, 120][int(dynamic[1]) - 1] if dynamic else 78
            groups[FOLDERS[folder]].append(Recording(root, velocity, int(variation[1]) if variation else 0,
                                                     row["path"], row["sha"], row["size"]))
    return {identifier: list(select(records, STYLES[identifier])) for identifier, records in groups.items()}


def sfz_samples(archive, file, velocity=None):
    member = next(path for path in archive.namelist() if path.endswith("/" + file))
    root_dir = member.split("/", 1)[0]
    source = re.sub(r"//[^\n]*", "", archive.read(member).decode("utf-8-sig"))
    group = {}
    for section, values in re.findall(r"<(group|region)>([^<]*)", source):
        data = dict(re.findall(r"(\w+)\s*=\s*([^\s]+)", values))
        if section == "group":
            group = data
            continue
        region = group | data
        path = region["sample"].replace("\\", "/").removeprefix("../")
        variation = re.search(r"_rr(\d+)", path)
        level = int(region.get("hivel", 127))
        center = region.get("pitch_keycenter")
        if center is None and region.get("lokey") == region.get("hikey"):
            center = region.get("lokey")
        if center is None:
            raise ValueError(f"SFZ sample has no root key: {path}")
        yield Recording(int(center), velocity or level,
                        int(variation[1]) if variation else 0, f"{root_dir}/{path}")


def archive_entries(archives):
    tuba = archives["war-tuba"]
    sax = archives["weresax"]
    result = {
        identifier: [
            sample for sample in sfz_samples(tuba, f"Programs/poly/{articulation}_cnd.sfz")
            if sample.path.rsplit("/", 1)[-1] not in OMIT_TUBA_TAKES
        ]
        for identifier, articulation in ((56, "sustain"), (57, "staccato"), (58, "staccatissimo"))
    }
    result[59] = [
        sample for dynamic, velocity in (("piano", 35), ("forte", 116))
        for sample in sfz_samples(sax, f"Programs/alto_map_{dynamic}_condenser.sfz", velocity)
    ]
    return {identifier: list(select(records, STYLES[identifier], True)) for identifier, records in result.items()}


def download(entries):
    store = WORK / "wavs"
    store.mkdir(exist_ok=True)

    def recording(item):
        name = "vcsl" if item.path.startswith("Aerophones/") else "vsco"
        repo, rev = REPOS[name]
        url = f"https://raw.githubusercontent.com/{repo}/{rev}/{quote(item.path)}"
        fetch_checked(url, store / f"{item.sha}.wav", item.sha, item.size)

    samples = {item.sha: item for group in entries.values() for item in group}
    with ThreadPoolExecutor(max_workers=24) as pool:
        archives = [
            pool.submit(fetch_checked, url, WORK / f"{name}.zip", sha)
            for name, (url, sha) in ARCHIVES.items()
        ]
        for index, _ in enumerate(pool.map(recording, samples.values()), 1):
            if index % 100 == 0 or index == len(samples):
                print(f"Verified Versilian recordings: {index}/{len(samples)}", flush=True)
        for archive in archives:
            archive.result()


def read_recording(record, style, archive):
    source = WORK / "wavs" / f"{record.sha}.wav" if record.sha else io.BytesIO(archive.read(record.path))
    audio, rate = sf.read(source, dtype="float32", always_2d=True)
    audio = sosfilt(butter(2, 21., btype="highpass", fs=rate, output="sos"), audio[:, :2], axis=0)
    block = max(1, rate // 250)
    usable = len(audio) // block * block
    power = np.mean(audio[:usable].reshape(-1, block, audio.shape[1]) ** 2, axis=(1, 2))
    active = np.flatnonzero(power > max(1e-10, power.max() * .0009))
    if not active.size:
        raise ValueError(f"Silent recording: {record.path}")
    limit = {"long": 2.48, "vib": 2.35, "short": 0.94, "fall": 1.8}[style.kind]
    first = max(0, int(active[0]) - 4) * block
    end = min(len(audio), first + round(rate * limit), (int(active[-1]) + 24) * block)
    audio = audio[first:end]
    if rate != RATE:
        common = gcd(rate, RATE)
        audio = resample_poly(audio, RATE // common, rate // common, axis=0)
    if audio.shape[1] == 2:
        mid = np.mean(audio, axis=1)
        side = (audio[:, 0] - audio[:, 1]) * .5
        if np.dot(side, side) < .003 * np.dot(mid, mid):
            audio = mid[:, None]
    return audio.astype(np.float32)


def hz(root):
    return 440. * 2. ** ((root - 69) / 12.)


def pitch_candidates(audio, root, offsets, kind):
    mono = audio.mean(axis=1)
    start = min(int(RATE * (.29 if kind in ("long", "vib") else .045)), len(mono) // 4)
    window = mono[start:start + int(RATE * .37)].astype(np.float64)
    if len(window) < 1000:
        return []
    window -= window.mean()
    length = len(window)
    covariance = correlate(window, window, method="fft")[length - 1:]
    power = np.r_[0., np.cumsum(window * window)]
    result = []
    for offset in offsets:
        period = RATE / hz(root + offset)
        lags = np.arange(max(2, int(period * .960)), min(length // 3, int(period * 1.044) + 2))
        if not len(lags):
            continue
        confidence = covariance[lags] / np.sqrt(np.maximum(1e-16, power[-1 - lags] * (power[-1] - power[lags])))
        index = int(np.argmax(confidence))
        lag = lags[index]
        a, b, c = covariance[lag - 1:lag + 2]
        fractional = float(np.clip(.5 * (a - c) / (a - 2. * b + c), -.5, .5)) if a - 2. * b + c else 0.
        ratio = (lag + fractional) / period
        if .963 < ratio < 1.041:
            result.append((offset, float(confidence[index]), ratio))
    return result


def octave_for(takes, style):
    votes = Counter()
    for record, audio in takes:
        candidates = pitch_candidates(audio, record.root, [-12, 0, 12], style.kind)
        if candidates:
            confidence = max(score for _, score, _ in candidates)
            if confidence >= .58:
                # Multiples of the true period also correlate. Keep the shortest
                # strong period so a prominent second harmonic stays in register.
                votes[max(shift for shift, score, _ in candidates if score >= confidence - .045)] += 1
    if not votes:
        raise ValueError(f"Couldn't verify the sounding octave for {style.directory}")
    highest = max(votes.values())
    return min((shift for shift, count in votes.items() if count == highest), key=abs)


def loop_points(mono, frequency):
    if len(mono) < int(RATE * .38):
        return (0, 0)
    period = RATE / frequency
    duration = min(int(RATE * .97), len(mono) // 2)
    span = round(max(2, round(duration / period)) * period)
    first = max(OVERLAP + 128, int(min(RATE * .75, len(mono) * .31)))
    last = first + span
    if last + 128 > len(mono):
        first = max(OVERLAP + 128, len(mono) - span - OVERLAP)
        last = first + span
    lead = mono[first - OVERLAP:first]
    energy = float(np.dot(lead, lead))

    def alignment(shift):
        tail = mono[last + shift - OVERLAP:last + shift]
        return float(2. * np.dot(lead, tail)) / max(1e-10, energy + float(np.dot(tail, tail)))

    radius = min(len(mono) - last - 2, max(4, round(period / 2)), 340)
    if radius < 2:
        return (0, 0)
    return first, last + max(range(-radius, radius + 1), key=alignment)


def prepare(record, audio, style, octave):
    root = record.root + octave
    candidates = pitch_candidates(audio, root, [0], style.kind) if style.kind != "fall" else []
    tune = candidates[0][2] if candidates and candidates[0][1] > .54 else 1.
    start, end = loop_points(audio.mean(axis=1), hz(root) / tune) if style.loop else (0, 0)
    fade_in = min(len(audio) // 8, round(RATE * .004))
    fade_out = min(len(audio) // 6, round(RATE * (.12 if style.loop else .065)))
    if end:
        # The player loops inside this region, and reverse patches use the same audio.
        end_pad = min(len(audio), end + int(RATE * .17))
        audio = audio[:end_pad]
    audio[:fade_in] *= np.linspace(0., 1., fade_in)[:, None]
    audio[-fade_out:] *= np.linspace(1., 0., fade_out)[:, None]
    body = audio[start:end] if end else audio[:int(RATE * .28)]
    return (root, record.velocity, audio, tune, start, end, float(np.sqrt(np.mean(body ** 2))))


def assemble(entries, build_id):
    pending = BANK.with_suffix(".pending")
    temporary = WORK / "winds.payload"
    directory = []
    manifest = {}
    with (zipfile.ZipFile(WORK / "war-tuba.zip") as tuba,
          zipfile.ZipFile(WORK / "weresax.zip") as sax):
        archives = {"war-tuba": tuba, "weresax": sax}
        entries |= archive_entries(archives)
        try:
            with temporary.open("wb") as payload:
                for identifier, style in STYLES.items():
                    archive = archives.get(style.directory.split("/")[0])
                    items = [(record, read_recording(record, style, archive)) for record in entries[identifier]]
                    octave = 0 if archive else (
                        manifest[25]["octave"] if identifier in (28, 29) else octave_for(items, style)
                    )
                    takes = [prepare(record, audio, style, octave) for record, audio in items]
                    medians = {level: np.median([row[-1] for row in takes if row[1] == level])
                               for level in {row[1] for row in takes}}
                    for root, level, audio, tune, start, end, _ in sorted(takes, key=lambda row: row[:2]):
                        target = .069 + .132 * level / 127
                        gain = min(9., target / max(.002, medians[level]), .93 / np.max(np.abs(audio)))
                        pcm = np.rint(audio * (32_767 * gain)).astype("<i2")
                        directory.append(struct.pack("<BBBBIIfII", identifier, root, level, pcm.shape[1] - 1,
                                                     payload.tell(), len(pcm), tune, start, end))
                        payload.write(pcm.tobytes())
                    manifest[identifier] = {
                        "source": style.directory, "octave": octave, "recordings": len(takes),
                        "loops": sum(bool(row[5]) for row in takes), "roots": sorted({row[0] for row in takes}),
                    }
                    print(f"{identifier:2}: {style.directory}, {len(takes)} takes, octave {octave:+}", flush=True)
            with pending.open("wb") as output, temporary.open("rb") as audio:
                output.write(struct.pack("<8sII", b"NCTWND01", RATE, len(directory)))
                output.writelines(directory)
                shutil.copyfileobj(audio, output, length=2**20)
            if pending.stat().st_size > 320 * 2**20 or len(directory) > 4096:
                raise ValueError("Winds PCM resource exceeds the plugin format limits")
            pending.replace(BANK)
            with BANK.open("rb") as resource:
                checksum = hashlib.file_digest(resource, "sha256").hexdigest()
            MANIFEST.write_text(json.dumps({"build": build_id, "bytes": BANK.stat().st_size, "sha256": checksum,
                                            "recordings": len(directory), "sources": manifest}, indent=2) + "\n",
                                encoding="utf-8")
            print(f"{len(directory)} verified recordings, {BANK.stat().st_size / 2**20:.1f} MiB", flush=True)
        finally:
            temporary.unlink(missing_ok=True)
            pending.unlink(missing_ok=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--fetch-only", action="store_true")
    args = parser.parse_args()
    WORK.mkdir(parents=True, exist_ok=True)
    build_id = hashlib.sha256(Path(__file__).read_bytes()).hexdigest()
    if not args.fetch_only and BANK.is_file() and MANIFEST.is_file():
        metadata = json.loads(MANIFEST.read_text(encoding="utf-8"))
        if metadata.get("build") == build_id and metadata.get("bytes") == BANK.stat().st_size:
            with BANK.open("rb") as resource:
                if hashlib.file_digest(resource, "sha256").hexdigest() == metadata.get("sha256"):
                    print(f"Using the existing {metadata['recordings']}-recording Winds bank")
                    return
    entries = versilian_entries()
    download(entries)
    if not args.fetch_only:
        assemble(entries, build_id)


if __name__ == "__main__":
    main()
