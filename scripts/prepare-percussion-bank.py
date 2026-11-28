"""Build the Noctave Cinematic Percussion resource from licensed recordings."""

import argparse
from collections import defaultdict
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass, replace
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


WORK = Path(__file__).resolve().parents[1] / "target/percussion-bank"
BANK = WORK / "CinematicPercussion.pcm"
MANIFEST = WORK / "percussion-bank.json"
RATE = 44_100
OVERLAP = 2048
REPOS = {
    "vsco": ("sgossner/VSCO-2-CE", "440300901dfe9275fd84e0b7763af1f8443ae62e"),
    "vcsl": ("sgossner/VCSL", "c1ea7bcc3c7309650ab0da9d15c9cd1fbc4a4c7e"),
}
TAIKO_REV = "98b4bd1e35cebf0da9ed777aad3c1055e0024ff7"
TAIKO_SHA = "b0e71b26e177cf6b2916426d2b222ac171378a8976c055d6632e2563b24cf197"
IOWA_URL = "https://theremin.music.uiowa.edu/" + quote("sound files/MIS Pitches - 2014/Percussion/Tamtams/")
IOWA_FILES = {
    "20windgong.ff.stereo.aif": "510945b6360aa93143158b75f1c72fc31898da75172ebc64fb2fae14315c675f",
    "22tamtam.ff.stereo.aif": "85ec2d3cfaf1016076d6bce650ccee900275c67d4b3d864c598bb723e02bd031",
    "28tamtam.ff.stereo.aif": "1340bdd241e4563d420c5ceb42ca0f5186e4ad650a4908184a4e6d9ba8c4b002",
    "40tamtam.ff.stereo.aif": "d0033efe6ba681405002aa9ffda957bf44f8a887b3901c3c4b91cb4cefac29b7",
    "20windgong.bow.stereo.aif": "c579e81abe1507cf0124fe14346aac10ddaff9138a70897aae3a8616d4748923",
    "22tamtam.bow.stereo.aif": "cb42f640016973b02c8b36e501c16afd9c964eb67b476fd3f5915b8e82054f76",
    "28tamtam.bow.stereo.aif": "f8669de387792fd816d0b2f0c9e6918fd1278fc0ad8dcb3c95e4f6edbe94511d",
    "40tamtam.bow.stereo.aif": "18cb3ccda77c173f5e42628f737e073e3e100d32202718305629b94f584551b8",
}

# FreePats' verified sounding notes for the corresponding VCSL Timpani 2
# takes, plus the starting correction in cents before measuring each take.
TIMPANI = {
    "1B": (38, 0), "1C": (39, -60), "1D": (42, 0), "2A": (43, 55),
    "2B": (45, 0), "3A": (46, 50), "3B": (47, -50), "3C": (49, -30),
    "4A": (53, 20), "5A": (55, 50), "5B": (57, 15),
}
ROLL_ROOTS = (42, 47, 49, 52, 55)
WORDS = {"ppp": 21, "pp": 32, "p": 44, "mp": 62, "mf": 81, "f": 102, "ff": 115, "fff": 123}


@dataclass(frozen=True)
class Style:
    folder: str
    pattern: str
    length: float
    kind: str = "hit"
    gain_limit: float = 8.


PERC = "Percussion"
SKIN = "Membranophones/Struck Membranophones"
METAL = "Idiophones/Struck Idiophones"
SUS1 = f"{METAL}/Suspended Cymbal 1"
SUS2 = f"{METAL}/Suspended Cymbal 2"
BD2 = f"{SKIN}/Bass Drum 2"
ROPE = f"{SKIN}/Snare Drum, Rope Tension"
GONG = f"{METAL}/Gong 1"
TREE = f"{METAL}/Mark Trees/Legacy"
STYLES = {
    1: Style(f"{SKIN}/Timpani 2/Hit", r"Timpani\d+[A-Z]_hit_v\d_rr\d_main.wav", 4.75, "tuned"),
    2: Style(f"{PERC}/Timpani/Rolls", r"Timpani\d_Roll_v\d_rr\d_Sum.wav", 7.2, "tuned_roll"),
    3: Style(PERC, r"BDrumNewhit_v\d_rr\d_Sum.wav", 5.6),
    4: Style(BD2, r"bassdrum_hit_[pfm]+\d?.wav", 5.8),
    5: Style(BD2, r"bassdrum_roll_[pfm]+.wav", 6.5, "roll"),
    6: Style(BD2, r"bassdrum_cresc_short.wav", 5.8, "swell"),
    7: Style(BD2, r"bassdrum_cresc_med.wav", 9., "swell"),
    8: Style(BD2, r"bassdrum_rub\d+.wav", 8.5, "texture"),
    9: Style(f"{SKIN}/Legacy Toms/tenor_lower", r"tenor_[pfm]+_rr\d.wav", 2.35),
    10: Style(f"{SKIN}/Legacy Toms/tenor_higher", r"tenorH_[pfm]+_rr\d.wav", 2.35),
    11: Style(PERC, r"Snare2-HitSN_v\d_rr\d_Sum.wav", 1.82),
    12: Style(PERC, r"Snare2-HitNS_v\d_rr\d_Sum.wav", 1.82),
    13: Style(PERC, r"Snare2-rollSN_v\d_rr\d_Sum.wav", 6.05, "roll"),
    14: Style(PERC, r"Snare2-taps_v\d_rr\d_Sum.wav", 1.35),
    15: Style(f"{ROPE}/Low", r"RopeSnare_low_sn_Main_vl\d_rr\d.wav", 2.45),
    16: Style(f"{ROPE}/Hi", r"RopeSnare_hi_sn_Main_vl\d_rr\d.wav", 2.45),
    17: Style(ROPE, r"RopeSnare_sidestick_Main_vl\d_rr\d.wav", 1.35),
    18: Style(SUS1, r"susCymb1_hit_[pfm]+\d.wav", 9.5),
    19: Style(SUS1, r"susCymb1_hit_stick_[pfm]+\d.wav", 8.4),
    20: Style(SUS1, r"susCymb1_hit_bell_[pfm]+\d.wav", 7.0),
    21: Style(SUS1, r"susCymb1_roll_[pfm]+\d_nloop.wav", 6.5, "roll"),
    22: Style(SUS1, r"susCymb1_cresc_1\.5s.wav", 7.4, "swell"),
    23: Style(SUS1, r"susCymb1_cresc_4s.wav", 10., "swell"),
    24: Style(SUS1, r"susCymb1_cresc_7\.5s.wav", 13.8, "swell"),
    25: Style(SUS1, r"susCymb1_bow_\d+.wav", 9.0, "texture"),
    26: Style(SUS1, r"susCymb1_scrape_\d.wav", 6.0, "texture"),
    27: Style(SUS2, r"susCymb2_hit_[pfm]+\d.wav", 8.3),
    28: Style(SUS2, r"susCymb2_hit_stick_[pfm]+\d.wav", 7.7),
    29: Style(SUS2, r"susCymb2_hit_bell_[pfm]+\d.wav", 6.5),
    30: Style(SUS2, r"susCymb2_roll_[pfm]+\d_nloop.wav", 6.3, "roll"),
    31: Style(SUS2, r"susCymb2_cresc_2\.5s2.wav", 8.2, "swell"),
    32: Style(SUS2, r"susCymb2_cresc_4s.wav", 10., "swell"),
    33: Style(SUS2, r"susCymb2_cresc_7s.wav", 13.5, "swell"),
    34: Style(SUS2, r"susCymb2_bowed_\d+.wav", 9.0, "texture"),
    35: Style(SUS2, r"susCymb2_scrape_\d.wav", 6.0, "texture"),
    36: Style(f"{METAL}/Clash Cymbals 1", r"cymbal_crash1_[pfm]+\d\.wav", 8.9),
    37: Style(PERC, r"cymbal-crashshort_v1.wav", 2.0),
    38: Style(f"{METAL}/Clash Cymbals 2", r"cymbal_crash2_[pfm]+\d\.wav", 8.9),
    39: Style(GONG, r"gong_[pfm]+.wav", 13.4),
    40: Style(GONG, r"gong_2_[pfm]+.wav", 12.4),
    41: Style(GONG, r"gong_scrape_[pfm]+.wav", 8.1, "texture"),
    42: Style("iowa", "20windgong.ff.stereo.aif", 13.8),
    43: Style("iowa", "20windgong.bow.stereo.aif", 13.8, "texture"),
    44: Style("iowa", "22tamtam.ff.stereo.aif", 13.8),
    45: Style("iowa", "22tamtam.bow.stereo.aif", 13.8, "texture"),
    46: Style("iowa", "28tamtam.ff.stereo.aif", 13.8),
    47: Style("iowa", "28tamtam.bow.stereo.aif", 13.8, "texture"),
    48: Style("iowa", "40tamtam.ff.stereo.aif", 13.8),
    49: Style("iowa", "40tamtam.bow.stereo.aif", 13.8, "texture"),
    50: Style(f"{METAL}/Anvil", r"Anvil_Hit\d_v\d_rr\d_Mid.wav", 4.5),
    51: Style(f"{METAL}/Brake Drum", r"BrakeDrum1_Hammer_v\d_rr\d_Mid.wav", 4.7),
    52: Style(f"{METAL}/Brake Drum", r"BrakeDrum1_Bowed_rr\d_Mid.wav", 7.9, "texture"),
    53: Style(PERC, r"BellTree_Stroke\d_v1_Sum.wav", 7.0, "texture"),
    54: Style(TREE, r"windchimes_(?:asc|fastAsc)\d.wav", 9.4, "texture"),
    55: Style(TREE, r"windchimes_desc\d.wav", 9.4, "texture"),
    56: Style(TREE, r"windchimes_random.wav", 9.8, "texture"),
    57: Style(f"{METAL}/Woodblock", r"wood_click.*\.wav", 1.20),
    58: Style(f"{METAL}/Slit Drum", r"LogDrumLo_MedM_v\d_rr\d_Sum.wav", 1.9),
    59: Style(f"{METAL}/Slit Drum", r"LogDrumHi_MedM_v\d_rr\d_Sum.wav", 1.8),
    60: Style(f"{SKIN}/Frame Drum", r"HDrumL_Hit_v\d_rr\d_Sum.wav", 2.3),
    61: Style(f"{SKIN}/Frame Drum", r"HDrumL_HitMuted_v\d_rr\d_Sum.wav", 1.65),
    62: Style(PERC, r"Tamb1-Hit_v\d_rr\d_Sum.wav", 1.8),
    63: Style(PERC, r"Tamb1-Roll_v\d_rr\d_Sum.wav", 6.9, "roll"),
    64: Style("Membranophones/Other Membranophones/Ocean Drum", r"OceanDrum_Sus_\d_Mid.wav", 12.2, "texture", 42.),
    65: Style("taiko", "Taiko Drum 1", 4.1),
    66: Style("taiko", "Taiko Drum 2", 4.1),
    67: Style("taiko", "Taiko Drum 1-high", 3.5),
    68: Style("taiko", "Taiko Drum 2-high", 3.5),
    69: Style("taiko", "Taiko Drum Sticks", 2.45),
}


@dataclass(frozen=True)
class Recording:
    name: str
    library: str
    velocity: int = 80
    root: int = 60
    cents: int = 0
    sha: str = ""
    size: int = 0


def fetch(url, path, end_byte=None):
    pending = path.with_name(path.name + ".download")
    try:
        subprocess.run([
            "curl.exe" if os.name == "nt" else "curl", "--fail", "--silent", "--show-error",
            "--location", "--retry", "2", "--connect-timeout", "16", "--max-time", "160",
            *(["--range", f"0-{end_byte}"] if end_byte is not None else []),
            "--output", str(pending), url,
        ], check=True)
        pending.replace(path)
    finally:
        pending.unlink(missing_ok=True)


def checksum(path, blob_size=None):
    if not path.is_file() or (blob_size is not None and path.stat().st_size != blob_size):
        return None
    digest = hashlib.sha256() if blob_size is None else hashlib.sha1(f"blob {blob_size}\0".encode())
    with path.open("rb") as stream:
        while block := stream.read(2**20):
            digest.update(block)
    return digest.hexdigest()


def checked(url, path, expected, blob_size=None, end_byte=None):
    if checksum(path, blob_size) != expected:
        fetch(url, path, end_byte)
        if checksum(path, blob_size) != expected:
            path.unlink(missing_ok=True)
            raise ValueError(f"Checksum mismatch for {url}")


def iowa_path(name):
    return WORK / (name.removesuffix(".aif") + ".clip.aif")


def versilian_entries():
    groups = defaultdict(list)
    folders = defaultdict(list)
    for identifier, style in STYLES.items():
        folders[style.folder].append((identifier, re.compile(style.pattern, re.I)))
    for library, (repo, rev) in REPOS.items():
        catalog = WORK / f"{library}.json"
        if not catalog.is_file():
            fetch(f"https://api.github.com/repos/{repo}/git/trees/{rev}?recursive=1", catalog)
        data = json.loads(catalog.read_text(encoding="utf-8-sig"))
        if data["sha"] != rev or data["truncated"]:
            raise ValueError(f"Unexpected Versilian tree: {library}")
        for record in data["tree"]:
            folder, _, filename = record["path"].rpartition("/")
            for identifier, pattern in folders.get(folder, ()):
                if pattern.fullmatch(filename):
                    groups[identifier].append(Recording(record["path"], library, sha=record["sha"], size=record["size"]))
    result = {}
    for identifier, records in groups.items():
        versions = [re.search(r"_vl?(\d)(?=[_.])", item.name, re.I) for item in records]
        ranks = sorted({int(match[1]) for match in versions if match})
        for item, version in zip(records, versions):
            file = item.name.rsplit("/", 1)[-1]
            if identifier == 1:
                note = re.match(r"Timpani(\d+[A-Z])_", file)[1]
                if note not in TIMPANI:
                    continue
                root, cents = TIMPANI[note]
                velocity = {2: 34, 3: 77, 5: 118}[int(version[1])]
                item = replace(item, root=root, cents=cents, velocity=velocity)
            elif identifier == 2:
                drum = int(re.match(r"Timpani(\d)_", file)[1])
                item = replace(item, root=ROLL_ROOTS[drum - 1], velocity=47 if int(version[1]) == 3 else 112)
            elif version and len(ranks) > 1:
                position = ranks.index(int(version[1]))
                item = replace(item, velocity=round(29 + 92 * position / (len(ranks) - 1)))
            else:
                match = re.search(r"_(ppp|pp|mp|mf|fff|ff|p|f)(?=\d|_|\.)", file)
                if match:
                    item = replace(item, velocity=WORDS[match[1]])
            result.setdefault(identifier, []).append(item)
    return result


def fetch_sources(entries):
    wavs = WORK / "wavs"
    wavs.mkdir(exist_ok=True)

    def recording(item):
        repo, rev = REPOS[item.library]
        checked(f"https://raw.githubusercontent.com/{repo}/{rev}/{quote(item.name)}",
                wavs / f"{item.sha}.wav", item.sha, item.size)

    with ThreadPoolExecutor(max_workers=18) as pool:
        auxiliary = [
            pool.submit(checked, f"https://codeload.github.com/floe-audio/Taiko-Drums/zip/{TAIKO_REV}",
                        WORK / "taiko.zip", TAIKO_SHA),
        ]
        # These ranges retain 11 seconds of the strike and 15 seconds of the bow.
        auxiliary.extend(pool.submit(checked, IOWA_URL + name, iowa_path(name), digest,
                                     end_byte=3_999_999 if ".bow." in name else 2_999_999)
                         for name, digest in IOWA_FILES.items())
        files = {item.sha: item for group in entries.values() for item in group}
        for index, _ in enumerate(pool.map(recording, files.values()), 1):
            if not index % 50 or index == len(files):
                print(f"Verified Versilian recordings: {index}/{len(files)}", flush=True)
        for item in auxiliary:
            item.result()


def other_entries(archive):
    result = {
        identifier: [Recording(style.pattern, "iowa", 111)]
        for identifier, style in STYLES.items() if style.folder == "iowa"
    }
    lua = archive.read(next(name for name in archive.namelist() if name.endswith("/floe.lua"))).decode("utf-8")
    root = archive.namelist()[0].split("/")[0]
    for identifier, style in STYLES.items():
        if style.folder != "taiko":
            continue
        start = lua.index(f'name = "{style.pattern}"')
        stop = lua.find("\n        name = ", start + 10)
        text = lua[start:stop if stop > 0 else None]
        layers = list(re.finditer(r"velocity_range\s*=\s*\{\s*(\d+),\s*(\d+)\s*\}", text))
        samples = []
        for index, level in enumerate(layers):
            end = layers[index + 1].start() if index + 1 < len(layers) else len(text)
            paths = re.findall(r'"(Samples/[^"]+\.flac)"', text[level.end():end])
            low, high = map(int, level.groups())
            velocity = (low + high + 1) // 2
            for path in paths:
                name = f"{root}/library/{path}"
                archive.getinfo(name)
                samples.append(Recording(name, "taiko", velocity))
        if not samples:
            raise ValueError(f"No Taiko takes for {style.pattern}")
        result[identifier] = samples
    return result


def trim(item, style, archive):
    if item.sha:
        path = WORK / "wavs" / f"{item.sha}.wav"
    elif item.library == "taiko":
        path = io.BytesIO(archive.read(item.name))
    else:
        path = iowa_path(item.name)
    audio, rate = sf.read(path, dtype="float32", always_2d=True)
    audio = sosfilt(butter(2, 14., btype="highpass", fs=rate, output="sos"), audio[:, :2], axis=0)
    block = rate // 320
    powers = np.mean(audio[:len(audio) // block * block].reshape(-1, block, audio.shape[1]) ** 2, axis=(1, 2))
    threshold = (.000018 if style.kind in ("swell", "texture") else .00018) * powers.max()
    active = np.flatnonzero(powers > max(1e-11, threshold))
    if not len(active):
        raise ValueError(f"Silent recording: {item.name}")
    onset = max(0, int(active[0]) - (13 if style.kind in ("swell", "texture") else 3)) * block
    end = min(len(audio), onset + round(style.length * rate), (int(active[-1]) + 88) * block)
    audio = audio[onset:end]
    if rate != RATE:
        divisor = gcd(rate, RATE)
        audio = resample_poly(audio, RATE // divisor, rate // divisor, axis=0)
    if audio.shape[1] == 2:
        mid = audio.mean(axis=1)
        side = (audio[:, 0] - audio[:, 1]) * .5
        if np.dot(side, side) < .0008 * np.dot(mid, mid):
            audio = mid[:, None]
    return audio.astype(np.float32, copy=False)


def frequency(midi):
    return 440. * 2. ** ((midi - 69) / 12.)


def tune_timpani(audio, item, roll):
    mono = audio.mean(axis=1)
    starts = (.55, 1.15, 1.75, 2.35) if roll else (.12,)
    windows = [mono[round(t * RATE):round((t + .52) * RATE)] for t in starts]
    spectra = []
    size = 131072
    for signal in windows:
        if len(signal) >= 2048:
            spectrum = np.abs(np.fft.rfft(signal * np.hanning(len(signal)), size))
            spectra.append(spectrum / max(spectrum.max(), 1e-9))
    if not spectra:
        return item.root, 2. ** (item.cents / 1200.)
    spectrum = np.mean(spectra, axis=0)
    offset = np.arange(-136., 137., 2.) if roll else np.arange(item.cents - 59., item.cents + 60., 2.)
    bins = frequency(item.root) * size / RATE * 2. ** (-offset / 1200.)
    x = np.arange(len(spectrum))
    scores = (np.interp(bins, x, spectrum) + .44 * np.interp(bins * 1.5, x, spectrum)
              + .36 * np.interp(bins * 2., x, spectrum))
    cent = float(offset[int(scores.argmax())])
    return item.root, 2. ** (cent / 1200.)


def loop_roll(audio):
    length = len(audio)
    if length < round(RATE * .76):
        raise ValueError("Roll sample is too short to loop")
    # Choose an interior segment that excludes the recorded start and release.
    start = max(OVERLAP + 1024, int(length * .33))
    end = min(length - OVERLAP - 3, start + int(min(length * .29, RATE * 1.26)))
    lead = audio[start - OVERLAP:start].mean(axis=1)
    energy = float(np.dot(lead, lead))
    source = audio[end - OVERLAP - 1024:end + 1024].mean(axis=1)
    squared = np.r_[0., np.cumsum(source * source, dtype=np.float64)]
    similarity = 2. * np.correlate(source, lead, mode="valid") / (
        np.maximum(1e-10, energy + squared[OVERLAP:] - squared[:-OVERLAP]))
    return start, end + int(similarity.argmax()) - 1024


def prepare(item, style, archive):
    audio = trim(item, style, archive)
    pitched = style.kind in ("tuned", "tuned_roll")
    looped = style.kind in ("roll", "tuned_roll")
    root, tune = tune_timpani(audio, item, looped) if pitched else (item.root, 1.)
    start, end = loop_roll(audio) if looped else (0, 0)
    fade_in = min(len(audio) // 8, round(RATE * .0014))
    fade_out = min(len(audio) // 4, round(RATE * (.55 if style.length >= 6. else .15)))
    audio[:fade_in] *= np.linspace(0., 1., fade_in)[:, None]
    audio[-fade_out:] *= np.linspace(1., 0., fade_out)[:, None]
    block = RATE // 16
    body = audio[start:end] if looped else audio
    power = np.mean(body[:len(body) // block * block].reshape(-1, block, body.shape[1]) ** 2, axis=(1, 2))
    level = float(np.sqrt(np.quantile(power, .80))) if looped else float(np.sqrt(power.max()))
    return (root, item.velocity, audio, tune, start, end, level, int(not pitched) * 2, item.name)


def assemble(entries, build_id):
    directory = []
    index = {}
    stage = BANK.with_suffix(".pending")
    payload = WORK / "percussion.payload"
    try:
        with zipfile.ZipFile(WORK / "taiko.zip") as taiko, payload.open("wb") as body:
            entries |= other_entries(taiko)
            for identifier, style in STYLES.items():
                takes = [prepare(item, style, taiko) for item in entries[identifier]]
                medians = {level: np.median([row[6] for row in takes if row[1] == level])
                           for level in {row[1] for row in takes}}
                for root, velocity, audio, tune, start, end, _, flag, _ in sorted(takes, key=lambda row: row[:2]):
                    target = .086 + .153 * (velocity / 127.)
                    gain = min(style.gain_limit, target / max(.002, medians[velocity]), .94 / np.max(np.abs(audio)))
                    pcm = np.rint(audio * (32767. * gain)).astype("<i2")
                    directory.append(struct.pack("<BBBBIIfII", identifier, root, velocity,
                                                 flag | (pcm.shape[1] - 1), body.tell(), len(pcm), tune, start, end))
                    body.write(pcm.tobytes())
                index[identifier] = {
                    "source": style.folder, "pattern": style.pattern,
                    "recordings": len(takes), "loops": sum(bool(row[5]) for row in takes),
                    "roots": sorted({row[0] for row in takes}),
                    "files": [row[-1] for row in takes],
                }
                print(f"{identifier:2} {style.folder}/{style.pattern}: {len(takes)} takes", flush=True)
        with stage.open("wb") as output, payload.open("rb") as audio:
            output.write(struct.pack("<8sII", b"NCTPRC01", RATE, len(directory)))
            output.writelines(directory)
            shutil.copyfileobj(audio, output, length=2**20)
        if stage.stat().st_size > 320 * 2**20 or len(directory) > 4096:
            raise ValueError("The percussion bank exceeds the reader's size limits")
        stage.replace(BANK)
        MANIFEST.write_text(json.dumps({"build": build_id, "bytes": BANK.stat().st_size,
                                        "sha256": checksum(BANK), "recordings": len(directory),
                                        "sources": index}, indent=2) + "\n", encoding="utf-8")
        print(f"{len(directory)} verified recordings, {BANK.stat().st_size / 2**20:.1f} MiB", flush=True)
    finally:
        stage.unlink(missing_ok=True)
        payload.unlink(missing_ok=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--fetch-only", action="store_true")
    args = parser.parse_args()
    WORK.mkdir(parents=True, exist_ok=True)
    build_id = checksum(Path(__file__))
    if not args.fetch_only and BANK.is_file() and MANIFEST.is_file():
        meta = json.loads(MANIFEST.read_text(encoding="utf-8"))
        if meta.get("build") == build_id and meta.get("bytes") == BANK.stat().st_size and meta.get("sha256") == checksum(BANK):
            print(f"Using the existing {meta['recordings']}-recording Percussion bank")
            return
    entries = versilian_entries()
    fetch_sources(entries)
    if not args.fetch_only:
        assemble(entries, build_id)


if __name__ == "__main__":
    main()
