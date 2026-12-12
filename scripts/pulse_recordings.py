"""Pulse 1.1 close and room recordings, keyed by original instrument name."""
import hashlib
import io
import json
import os
from pathlib import Path
import re
import struct
import subprocess
import tempfile
import urllib.request
import zipfile

import numpy as np
import soundfile as sf
from scipy.signal import resample_poly

ROOT = Path(__file__).resolve().parents[1]
CACHE = ROOT / "target/pulse-recordings"
HASHES = json.loads(Path(__file__).with_name("pulse-sources.json").read_text())
PACKS = dict(B="big-rusty", F="frankensnare", G="gogodze-seventies",
             J="virtuosity-jazz", S="swirly-brushes", U="unruly-snares",
             P="virtuosity-percussion", H="body")
URLS = {name: f"https://audizer.com/sample-packs/{name}-wav.zip" for name in PACKS.values()}
URLS["body"] = "https://codeload.github.com/sfzinstruments/body_percussion/zip/refs/heads/main"
URLS["world"] = "https://github.com/freepats/world-percussion/releases/download/2020-09-05/WorldPercussion-SFZ+WAV-20200905.7z"

VCSL = "https://raw.githubusercontent.com/sgossner/VCSL/c1ea7bcc3c7309650ab0da9d15c9cd1fbc4a4c7e/"
for wav in HASHES:
    if wav.endswith(".wav"):
        folder = ("Idiophones/Struck Idiophones/Claps" if "Clap" in wav else
                  "Membranophones/Struck Membranophones/Bass Drum " +
                  ("1" if wav.startswith("BDrum") else "2"))
        URLS[Path(wav).stem] = VCSL + folder.replace(" ", "%20") + "/" + wav

# One row per kit, in MIDI order 36..51 excluding the roll performance at 48.
# No pad uses another kit's WAV. Suffixes on world and body takes select disjoint sets.
ROWS = [
"B Kick|B Side Stick|B Snare|F Claps|B Snare Edge|B Floor Tom 22|B Closed Hat|B Tom 18|H snap_l|B Tom 14|B Open Hat|P Shaker Down|B Crash|B Stack|B Ride",
"G Kick|G Side Stick|G Snare|H handclap|G Snare Edge|G Low Tom|G Tight Hat|G Mid Tom|H snap_r|G High Tom|G Half Hat|W EggShaker/soft|J Crash Sizzle|P Mute Triangle|J Flat Ride",
"V Low drum|F Aluminum Rimshot|F Aluminum 14x8|W HandClap/01_02|F Steel 12x5|F Mahogany 22x5|B Pedal Hat|F Sapele 16x7|U Woodblock Low|F Ash 10x6|B Loose Hat|P Cabasa|B China|P Vibraslap|B Ride Bell",
"U Kick Dirty|U Rimshot 14|U Snare 13|W HandClap/01_03|U Snare 14 Edge|U Low Tom 22|U Closed Hat|U Mid Tom 14|H pinkysnap_l|U High Tom 13|U Open Hat|P Shaker Up|U Crash|P High Agogo|U Ride",
"J Kick|J Cross Stick|J Snare|W HandClap/01_05|J Snare Buzz|J Floor Tom|J Closed Hat|P Low Timbale|H pinkysnap_r|J Rack Tom|J Open Hat|P Sleigh Bells|J Crash|P Open Triangle|J Ride",
"S Cajon Kick|S Snare Edge|S Snare|H fingerclap|S Snare Dig|S Tom 16|S Closed Hat|S Tom 12|H cheek_lin|S Tom 10|S Open Hat|W Maracas/01|S Crash|S Flutter|S Ride",
"B Kick Open|F Maple Side Stick|F Maple 14x5|W HandClap/01_06|F Maple Muted|P Low Conga|G Closed Hat|P Open Hi Conga|P Claves|P High Timbale|G Open Hat|P Tambourine|B Sizzle Crash|P Low Agogo|B Sizzle Ride",
"U Kick|U Side Stick|U Snare 14|W HandClap/01_07|U Snare 22|S Low Bongo|U Pedal Hat|S Hi Bongo|U Woodblock High|S Tom 8|U Loose Hat|W EggShaker/fast|U Crash Bow|P Cuica High|U Ride Bell",
"F Prepared Kick 22x14|J Rimshot|F Alder 20x12|W HandClap/01_08|J Snare Off-Center|P Low Bongo|J Pedal Hat|P Hi Bongo|P Hi Woodblock|P Mute Hi Conga|J Half Hat|W Maracas/02|S Broken Crash|P Guiro Short|J Ride Bell",
"S Marching Kick|F Birch 13x9 Rimshot|F Birch 13x9|V Ensemble|F Birch 14x8|S Djembe|S Pedal Hat|S Tom 13|P Low Woodblock|S Darbouka|S Half Hat|F Tambourine|S China|F Ziggurat|S Cowbell",
"H stomp_l|H shoulderout_l|H chestside_l|W HandClap/02_02|H chestside_r|H bellycenter_l|H cheek_lout|H bellyside_l|H cheek_rin|H head|H cheek_rout|W Tambourine/fast|S Splash|H heel_l|H halfstomp_l",
"W CajonFlamenco/1|W Castanets/0|F Maple 14x6.5|V Solo|F Mystery Wood 14x5|W Darbuka/doom|G Pedal Hat|W Bongos/1|W Claves/0|W Bongos/2|G Loose Hat|W Tambourine/0|P Guiro Long|P Cuica Low|P Cowbell",
]
EXTRAS = ["V Concert", "B Rimshot", "B Tom 15", "P Bell Tree",
          "H stomp_r", "W Darbuka/tak", "W LowConga/v", "W HighConga/v"]


def fetch(name):
    path = CACHE / name
    if name == "Electric Bass.pcm":
        path = next((p for p in [ROOT / "target/bass-bank" / name, path,
            Path(os.getenv("ProgramFiles", "C:/Program Files")) /
            "Noctave Lab/Plugins/Noctave Bass.vst3/Contents/Resources" / name]
                     if p.is_file()), None)
        if not path:
            raise FileNotFoundError("Build Noctave Bass first")
    elif not path.exists():
        with urllib.request.urlopen(URLS[path.stem], timeout=180) as response:
            data = response.read(70_000_000)
        if hashlib.sha256(data).hexdigest() != HASHES[name]:
            raise ValueError(name)
        path.write_bytes(data)
    with path.open("rb") as handle:
        if hashlib.file_digest(handle, "sha256").hexdigest() != HASHES[name]:
            raise ValueError(f"Source checksum failed for {path}")
    return path


def catalog():
    CACHE.mkdir(parents=True, exist_ok=True)
    from collections import defaultdict
    groups = defaultdict(list)
    for code, name in PACKS.items():
        with zipfile.ZipFile(fetch(name + ".zip")) as archive:
            for entry in archive.namelist():
                if not entry.endswith(".wav"):
                    continue
                stem = Path(entry).stem.split(" - ")[-1]
                if code == "H":
                    match = re.fullmatch(r"(.+?)(?:_vl(\d+))?_rr\d+", stem)
                    label, layer = match.groups()
                    velocity = 45 if layer == "1" else 112
                else:
                    label = stem.split(" (")[0]
                    velocity = 42 if "(soft)" in stem else 82 if "(medium)" in stem else 119
                groups[code + " " + label].append((velocity, entry, archive.read(entry)))
    with tempfile.TemporaryDirectory(dir=CACHE) as tmp:
        subprocess.run(["tar", "-xf", str(fetch("world.7z")), "-C", tmp], check=True)
        for path in sorted(Path(tmp).rglob("*.wav")):
            label = path.parent.name + "/" + path.stem
            for key in ROWS + EXTRAS:
                for pad in key.split("|"):
                    if pad.startswith("W ") and label.startswith(pad[2:]):
                        groups[pad].append((110, "FreePats/" + label, path.read_bytes()))
    for name in HASHES:
        if not name.endswith(".wav"):
            continue
        if name.startswith("Clap"):
            label, velocity = "V Ensemble", 110
        elif name.startswith("Solo"):
            label, velocity = "V Solo", int(name[-5])*30
        elif name.startswith("BDrum"):
            label, velocity = "V Concert", int(name.split("_v")[1][0])*18
        else:
            label = "V Low drum"
            velocity = {"pp": 24, "mp": 55, "mf": 85, "f": 106, "ff": 125}[
                Path(name).stem.split("_")[-1].rstrip("12")]
        groups[label].append((velocity, "VCSL/"+name, fetch(name).read_bytes()))
    return groups


def append_recordings(add):
    groups = catalog()
    used = set()
    def emit(source, pad):
        takes = sorted(groups[pad])
        if not takes:
            raise ValueError(pad)
        for velocity, path, data in takes:
            checksum = hashlib.sha256(data).digest()
            if checksum in used:
                raise ValueError("Duplicate recording " + path)
            used.add(checksum)
            audio, hz = sf.read(io.BytesIO(data), always_2d=True)
            audio = resample_poly(audio, 44100, hz, axis=0)
            # Remove leading silence only, preserving the start of the transient.
            peak = abs(audio).max()
            threshold = .08 if pad.startswith(("H heel", "H stomp")) else .006
            start = max(0, np.argmax(abs(audio).max(axis=1) > threshold*peak)-64)
            add(source, path, audio[start:], velocity=velocity)

    for kit, row in enumerate(ROWS):
        assert len(row.split("|")) == 15
        for i, pad in enumerate(row.split("|")):
            emit(65 + kit*15 + i, pad)

    # Only the two CC0 regular articulations, never the composite slap samples.
    with fetch("Electric Bass.pcm").open("rb") as bass:
        magic, rate, count = struct.unpack("<8sII", bass.read(16))
        assert magic == b"NCTBAS01" and rate == 48000
        records = sorted(struct.iter_unpack("<BBBBIIfIIf", bass.read(count*28)))
        for style, key, vel, take, offset, frames, tune, *_ in records:
            if style not in (0, 1) or vel != 111 or take != 1 or not 24 <= key <= 59:
                continue
            bass.seek(16 + count*28 + offset*2)
            audio = np.frombuffer(bass.read(frames*2), "<i2").astype(float)
            audio = resample_poly(audio, 147, 160)
            audio[-4410:] *= np.linspace(1, 0, 4410)
            add(245+style, f"Black and Blue Basses/{style}/{key}", audio, key, tune=tune)
    for source, pad in enumerate(EXTRAS, 247):
        emit(source, pad)
