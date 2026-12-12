"""Rebuild the CC0 kit and original FM percussion. Requires numpy and soundfile."""
import hashlib
import io
import json
import struct
import urllib.request
import zipfile
from pathlib import Path

import numpy as np
import soundfile as sf
from pulse_electronic import append_electronic, URLS as ELECTRONIC_URLS, DEAD
from pulse_recordings import append_recordings, HASHES, URLS

ROOT = Path(__file__).resolve().parents[1] / "target"
OUT = ROOT / "pulse-bank"
OUT.mkdir(exist_ok=True, parents=True)
URL = "https://clipabay.com/downloads/clipabay-free-drum-kit.zip"
SHA = "01511f2f9669b2a2dce0fa92122c66185c10d5948d291d24d1455e053e489d45"
archive = ROOT / "clipabay-free-drum-kit.zip"
if not archive.exists():
    with urllib.request.urlopen(URL, timeout=60) as response:
        data = response.read(20_000_000)
    if hashlib.sha256(data).hexdigest() != SHA:
        raise ValueError("Unexpected Clipabay download")
    archive.write_bytes(data)
if hashlib.sha256(archive.read_bytes()).hexdigest() != SHA:
    raise ValueError("Unexpected Clipabay kit checksum")

rate = 44100
records, pcm, manifest = bytearray(), bytearray(), []
rng = np.random.default_rng(1199)


def add(source, name, audio, root=60, velocity=127, tune=1.0):
    audio = np.array(audio, ndmin=1).reshape(len(audio), -1)
    if audio.shape[1] not in (1, 2) or not np.isfinite(audio).all():
        raise ValueError(name)
    audio[-220:] *= np.linspace(1, 0, 220)[:, None]
    records.extend(struct.pack("<4BIIfII", source, root, velocity, audio.shape[1]-1,
                               len(pcm), len(audio), tune, 0, 0))
    dither = rng.random(audio.shape) - rng.random(audio.shape)
    pcm.extend(np.rint(audio * (32000 / np.max(abs(audio))) + dither).astype("<i2").tobytes())
    manifest.append(dict(id=source, root=root, source=name, velocity=velocity, frames=len(audio)))


with zipfile.ZipFile(archive) as kit:
    hits = [p for p in kit.namelist() if p.endswith(".wav")]
    index = 0
    for folder in ("Kicks", "Snares", "Claps", "Hats", "Cymbals", "Percussion", "808s"):
        paths = sorted(p for p in hits if p.split("/")[1] == folder)
        notes = "F1 F#1 G1 G#1 A1 A#1 B1 C2 C#2 D2 D#2 E2".split()
        if folder == "808s":
            paths.sort(key=lambda p: notes.index(Path(p).stem.split()[-1]))
        for i, path in enumerate(paths):
            audio, hz = sf.read(io.BytesIO(kit.read(path)))
            if hz != rate:
                raise ValueError(path)
            if folder != "808s" or i == 0:
                index += 1
            add(index, path, audio, 29+i if folder == "808s" else 60)
    if len(manifest) != 67 or index != 56:
        raise ValueError("Kit layout changed")

# Short inharmonic attacks, pitch sweeps and stereo decaying partials.
for source, (name, base, ratio, depth, sweep, decay) in enumerate([
    ("Glass petal", 1046.5, 2.01, 2, 0, .49),
    ("Ion drop", 89, 1.51, 4, 1200, .19),
    ("Copper wire", 430, 3.72, 3, 33, .16),
    ("Laser", 210, 2, 1, 2300, .12),
    ("Soft tine", 659.25, 3, 1.4, 0, .35),
    ("Robot", 121, 4.4, 8, 190, .24),
    ("Pixel", 784, .5, 2, 540, .09),
    ("Frost", 1320, 1.41, 3, 54, .61),
], 57):
    t = np.arange(int(8*decay*rate))[:, None] / rate
    phase = 2*np.pi*(base*t*np.array([.999, 1.001]) + sweep*.036*(1-np.exp(-t/.036)))
    signal = np.sin(phase + depth*np.sin(phase*ratio)*np.exp(-6*t/decay))
    add(source, name, signal * np.exp(-t/decay) * np.minimum(t*1400, 1))

append_recordings(add)
electronic = append_electronic(add)
if 16 + len(records) + len(pcm) > 320 * 1024**2:
    raise ValueError("Bank exceeds sampler limit")
(OUT / "Pulse.pcm").write_bytes(struct.pack("<8sII", b"NCTPLS01", rate, len(manifest)) + records + pcm)
(OUT / "pulse-bank.json").write_text(json.dumps(dict(electronic=electronic, electronic_urls={**ELECTRONIC_URLS,"Dead Robot": DEAD}, recording_urls=URLS, archives=HASHES, url=URL, sha256=SHA, hits=manifest), indent=2))
