"""Load original CC0 electronic hits from verified supplier archives."""
from pathlib import Path
import hashlib
import io
import json
import subprocess
import zipfile

import numpy as np
import soundfile as sf
from scipy.signal import resample_poly

ROOT = Path(__file__).resolve().parents[1]
CACHE = ROOT / 'target/pulse-electro'
DEAD = "https://drive.usercontent.google.com/download?id=1kXygDD17lt46Tki7bbGpFsg0if60gW8G&export=download&confirm=t"
URLS = {
    "LMMS.zip": "https://codeload.github.com/LMMS/assets/zip/refs/heads/master",
    "assets.zip": "https://phaseforge.com.co/assets/free/PhaseForge_Free_CC0_Collection.zip",
}
INDEX = "5311913973-5314011124"


def fetch(name, sha):
    path = CACHE / name
    if not path.exists():
        span = INDEX if name == "index" else path.stem
        args = [] if name in URLS else ["--range", span]
        subprocess.run(["curl.exe", "-fsSL", "--retry", "2", "--max-filesize", "65000000",
                        *args, URLS.get(name, DEAD), "-o", str(path)], check=True)
    with path.open("rb") as handle:
        digest = hashlib.file_digest(handle, "sha256").hexdigest()
    if digest != sha:
        raise ValueError(f"Unverified archive {name}")


def catalog(verified_parts):
    hits = {}
    for archive in URLS:
        with zipfile.ZipFile(CACHE / archive) as z:
            for entry in z.namelist():
                path = Path(entry)
                if path.suffix not in (".flac", ".wav"):
                    continue
                source = archive + "/" + entry
                if archive == "assets.zip":
                    credits = z.read(str(path.with_name("SOURCES.txt").as_posix())).decode()
                    source += " " + credits.split(path.name)[1].strip().splitlines()[0]
                hits[path.stem] = (source, z.read(entry))

    # The ZIP directory sits above 4 GiB. Only the early one-shot folders are
    # needed. Rebase their local offsets against the first member and verify CRCs.
    parts = sorted((int(p.stem.split("-")[0]), p) for p in CACHE.glob("*.part")
                   if p.name in verified_parts)
    spans = []
    for start, path in parts:
        if not spans or spans[-1][0]+len(spans[-1][1]) != start:
            spans.append((start, bytearray()))
        spans[-1][1].extend(path.read_bytes())
    with zipfile.ZipFile(CACHE / "index") as z:
        entries = z.infolist()
        z.fp.close()
        base = entries[0].header_offset
        for start, data in spans:
            z.fp = io.BytesIO(data)
            for entry in entries:
                if not entry.filename.startswith(("Drum One Shots", "Glitch SFX")):
                    continue
                if not entry.filename.endswith(".wav"):
                    continue
                pos = entry.header_offset-base-start
                if pos < 0 or pos+entry.compress_size+256 > len(data):
                    continue
                old = entry.header_offset, entry._end_offset
                entry.header_offset, entry._end_offset = pos, len(data)
                hits[Path(entry.filename).stem.split("__")[-1]] = (
                    "Dead Robot/" + entry.filename, z.read(entry))
                entry.header_offset, entry._end_offset = old
    return hits


def audio(data):
    x, rate = sf.read(io.BytesIO(data), always_2d=True)
    if rate != 44100:
        x = resample_poly(x, 44100, rate, axis=0)
    peak = abs(x).max()
    if not peak > 0 or x.shape[1] > 2:
        raise ValueError("Silent or invalid hit")
    active = np.max(abs(x), axis=1)
    start = max(0, int(np.argmax(active > .01*peak))-44)
    end = min(len(x), len(x)-int(np.argmax(active[::-1] > .00012*peak))+441)
    return x[start:end]


def append_electronic(add):
    config = json.loads(Path(__file__).with_name("pulse-electronic.json").read_text())
    CACHE.mkdir(parents=True, exist_ok=True)
    for name, sha in config["sha256"].items():
        fetch(name, sha)
    presets = (ROOT / "plugins/noctave-pulse/src/patch.rs").read_text()
    expected = [f'electronic("{k["genre"]}", "{k["name"]}", {k["output_db"]}),' for k in config["kits"]]
    if expected != [line.strip() for line in presets.splitlines() if line.strip().startswith("electronic(")]:
        raise ValueError("Preset order does not match electronic bank")
    hits = catalog(config["sha256"])
    used = set()
    for index, kit in enumerate(config["kits"]):
        assert len(kit["pads"]) == 15
        for pad, name in zip([*range(36,48),49,50,51],kit["pads"]):
            source, data = hits[name]
            x = audio(data)
            fingerprint = hashlib.sha256(np.rint(x / abs(x).max() * 30000).astype("<i2")).digest()
            if fingerprint in used:
                raise ValueError("Repeated hit " + name)
            used.add(fingerprint)
            add(255, source, x, index, velocity=pad)
    for pad, name in enumerate(config["extras"],52):
        source, data = hits[name]
        add(255, source, audio(data), len(config["kits"]), velocity=pad)
    return config
