"""Assemble verified CC0 WAVs and original recorded-drum arrangements."""
from pathlib import Path
from functools import lru_cache
import hashlib
import io
import json
import re
import struct
import subprocess
import zipfile
import zlib

import numpy as np
import soundfile as sf
from scipy.signal import resample_poly
from scipy.ndimage import maximum_filter1d, uniform_filter1d

from pulse_recordings import PACKS, fetch
from pulse_electronic import DEAD, INDEX

ROOT = Path(__file__).resolve().parents[1]
CACHE = ROOT / "target/breaks-source"
OUT = ROOT / "target/breaks-bank"
OUT.mkdir(parents=True, exist_ok=True)
CACHE.mkdir(parents=True, exist_ok=True)
RATE = 44100


def verify(path, sha):
    with path.open("rb") as f:
        if hashlib.file_digest(f, "sha256").hexdigest() != sha:
            raise ValueError(f"Source checksum mismatch: {path}")


def recordings():
    parts = {}
    for name, sha in json.loads(Path(__file__).with_name("breaks-sources.json").read_text()).items():
        path = CACHE / name
        if not path.exists():
            span = INDEX if name == "index" else path.stem
            tmp = path.with_suffix(".download")
            subprocess.run(["curl.exe", "-fsSL", "--retry", "3", "--range", span,
                            "--max-filesize", "38000000", DEAD, "-o", str(tmp)], check=True)
            verify(tmp, sha)
            tmp.replace(path)
        verify(path, sha)
        if name != "index":
            parts[int(path.stem.split("-")[0])] = path.read_bytes()
    with zipfile.ZipFile(CACHE / "index") as z:
        entries = z.infolist()
        for i, item in enumerate(e for e in entries if e.filename.startswith("Percussion Loops/")
                                 and e.filename.endswith(".wav")):
            # The original ZIP writer wrapped local offsets above 4 GiB.
            offset = item.header_offset - entries[0].header_offset + 2**32
            for start, block in parts.items():
                p = offset - start
                if not 0 <= p < len(block):
                    continue
                if start + len(block) in parts:
                    block = block[p:] + parts[start + len(block)][:item.compress_size + 512]
                    p = 0
                p += 30 + sum(struct.unpack_from("<HH", block, p + 26))
                if p + item.compress_size > len(block):
                    continue
                data = zlib.decompress(block[p:p + item.compress_size], -15)
                if zlib.crc32(data) != item.CRC:
                    raise ValueError(item.filename)
                bpm = int(re.search(r"(\d+)bpm", item.filename)[1])
                yield i, item.filename, bpm, read(data)


def read(data):
    x, rate = sf.read(io.BytesIO(data), always_2d=True)
    if rate != RATE:
        x = resample_poly(x, RATE, rate, axis=0)
    return np.broadcast_to(x, (len(x), 2)).copy()

# Kick, main snare, ghost, open hat, extra accent grid positions.
PATTERNS = [
    ("Switchyard", "Jungle", 172, "G", "0 6 10 16 19 26", "4 12 20 28", "3 9 15 23 25 30", "2 14 22", "31"),
    ("Steel Transit", "DnB", 174, "B", "0 10 16 22 26", "4 12 20 28", "7 13 15 27 31", "6 14 18", "23 30"),
    ("Needle Drop", "Funk", 103, "G", "0 3 9 10 16 23 26", "4 12 20 28", "6 11 15 19 24 29", "10 18 30", "14 31"),
    ("Alley Cat", "Garage", 132, "J", "0 7 10 16 21 27", "4 12 20 28", "3 9 15 19 23 25", "2 14 22 30", "11 26"),
    ("Split Fuse", "Breakcore", 196, "U", "0 1 7 10 14 17 23 24 29", "4 11 12 18 20 26 28 31", "3 5 9 13 15 19 21 27 30", "6 22", "16 25"),
    ("Paper Cup", "Lo-Fi", 82, "S", "0 6 11 16 19 26 30", "4 12 20 28", "2 7 14 18 27", "10 24", "15 31"),
    ("Ocean Drive", "R&B", 94, "J", "0 7 9 14 16 23 25 26", "4 12 20 28", "11 17 19 30", "2 10 22 29", "6 15"),
    ("Afterburn", "Artcore", 182, "B", "0 6 8 11 16 18 24 27", "4 12 20 28 30", "3 9 19 23 26 31", "2 14 22", "15 29"),
    ("Vinyl Motor", "Jungle", 164, "U", "0 7 10 13 16 22 25 26", "4 12 18 28", "2 6 9 15 21 23 27 31", "8 14 30", "17 29"),
    ("Wild Honey", "Funk", 112, "J", "0 2 7 10 16 18 23 27", "4 12 20 28", "1 5 8 13 17 21 24 29", "6 14 26", "15 31"),
    ("Glass Floor", "Garage", 138, "G", "0 5 11 16 19 25 31", "4 12 20 28", "7 15 21 26", "2 10 18 30", "6 22"),
    ("Night Ferry", "Lo-Fi", 76, "U", "0 10 16 22 25", "4 12 20 28", "5 15 19 29", "6 26", "14 30"),
    ("Red Shift", "Breakcore", 210, "B", "0 2 8 10 15 16 17 22 27 30", "4 6 12 19 20 24 28 29", "3 7 11 13 21 25 31", "14 23", "9 26"),
    ("Indigo Silk", "R&B", 89, "S", "0 3 6 10 16 18 27", "4 12 20 28", "9 14 23 26 31", "2 15 22", "7 30"),
    ("Tidal Lock", "DnB", 178, "G", "0 9 10 16 26 30", "4 12 20 28", "3 6 11 14 19 22 25 31", "2 18", "15 23"),
    ("Silver Wing", "Artcore", 188, "J", "0 3 8 10 16 22 24 25", "4 12 20 28", "1 7 11 17 23 29 31", "6 14 26", "15 27 30"),
]

KITS = dict(G="Kick|Snare|Snare Edge|Tight Hat|Half Hat|Low Tom",
            B="Kick Open|Snare|Snare Edge|Closed Hat|Open Hat|Tom 14",
            U="Kick Dirty|Snare 13|Snare 14 Edge|Closed Hat|Loose Hat|High Tom 13",
            S="Cajon Kick|Snare|Snare Dig|Closed Hat|Half Hat|Tom 12",
            J="Kick|Snare|Snare Buzz|Closed Hat|Open Hat|Rack Tom")


@lru_cache(None)
def drum(kit, part, soft):
    name = KITS[kit].split("|")[part]
    with zipfile.ZipFile(fetch(PACKS[kit] + ".zip")) as archive:
        entries = [e for e in archive.namelist() if e.endswith(".wav")
                   and Path(e).stem.split(" - ")[-1].split(" (")[0] == name]
        entry = next((e for e in entries if ("(soft)" if soft else "(hard)") in e), entries[0])
        x = read(archive.read(entry))
        start = max(0, np.argmax(abs(x).max(axis=1) > abs(x).max() * .045) - 48)
        return x[start:] / abs(x).max(), entry


def arrange(pattern):
    name, category, bpm, kit, *rows = pattern
    step = RATE * 15 / bpm
    n = round(32 * step)
    mix = np.zeros((n, 2))
    swing = {"Garage": .24, "Lo-Fi": .17, "R&B": .15, "Funk": .09}.get(category, .02)
    groups = [set(map(int, row.split())) for row in rows]
    takes = set()
    for i in range(32):
        parts = [part for part, row in zip([0, 1, 2, 4, 5], groups) if i in row]
        if 4 not in parts and (i % 2 == 0 or (i % 8 in (3, 7) and category != "Lo-Fi")):
            parts.append(3)
        for part in parts:
            soft = part == 2 or (part == 3 and i % 4 != 0)
            x, source = drum(kit, part, soft)
            takes.add(source)
            level = [.93, .84, .24, .19, .29, .46][part]
            if i % 4:
                level *= [.88, .72, .83, .66][i % 4]
            if part == 4:
                x = x[:round(step * 1.9)].copy()
                x[-400:] *= np.linspace(1, 0, 400)[:, None]
            pos = round((i + (i % 2) * swing) * step)
            np.add.at(mix, (pos + np.arange(len(x))) % n, x * level)
    return name, category, bpm, 2, sorted(takes), mix

# Each index is a different original file, not a pitch or filter variant.
PICKS = """
DnB|134 Ion Rush|135 Tunnel Run|136 Alloy|137 Slipstream|114 Gravity Well|115 Rail Split
Breakbeat|51 Tape Crunch|52 Gravel|113 Low Rider|61 Headspace|144 Cut Glass|140 Volt|141 Neon Trace
Dubstep|56 Cloud Bass|139 Pressure|142 Mech|143 Strobe|146 Stealth|148 Quasar|149 Crater|155 Shiver
Garage|138 Platform|64 Overpass|156 Night Shift|160 Loft|161 Warehouse|162 Highrise
Lo-Fi|77 Ember|103 Rooftop|157 Static|158 Polaroid|159 Night Bus
Electro|62 Breakwire|63 Moon Pool|65 Rain Wire|145 Motion|151 Swerve|153 Lattice|154 Blueprint
Glitch|48 Bitrate|49 Microdot|50 Pinwheel|81 Modem|59 Console|102 Spokes
Tops|58 Lift|109 Samba|55 Clap Stack|80 Submerge|99 Rolling|101 Tripwire|106 Spark|107 Titanium|117 Fragment
"""
picks = {}
for line in PICKS.strip().splitlines():
    category, *rows = line.split("|")
    for row in rows:
        idx, name = row.split(" ", 1)
        picks[int(idx)] = name, category


def build():
    bank = [arrange(pattern) for pattern in PATTERNS]
    for i, source, bpm, x in recordings():
        if i not in picks:
            continue
        bars = min(4, round(len(x) * bpm / RATE / 240))
        n = round(RATE * 240 * bars / bpm)
        measured = len(x) * bpm / RATE / 240
        if n > len(x) + 4 or abs(measured - round(measured)) > .01:
            raise ValueError(source)
        bank.append((*picks[i], bpm, bars, [source], x[:n]))
    assert len(bank) == len(PATTERNS) + len(picks)
    table, pcm, manifest = bytearray(), bytearray(), []
    rows, labels = [], []
    rng = np.random.default_rng(817)
    for i, (name, category, bpm, bars, sources, x) in enumerate(bank):
        if not np.isfinite(x).all() or not 0 < len(x) <= RATE * 16:
            raise ValueError(name)
        x = x - x.mean(axis=0)
        rms = np.sqrt(np.mean(x*x))
        if rms < .001:
            raise ValueError(name)
        # Stereo-linked offline lookahead. The max filter extends beyond
        # the smoothing window so even isolated peaks stay below the ceiling.
        x *= min(2.65 / abs(x).max(), .115 / rms)
        peak = maximum_filter1d(abs(x).max(axis=1), 881, mode="wrap")
        reduction = np.minimum(1., .94 / np.maximum(peak, 1.e-9))
        x *= uniform_filter1d(reduction, 441, mode="wrap")[:, None]
        if np.max(abs(x)) > .941:
            raise ValueError(name)
        x[:16] *= np.linspace(0, 1, 16)[:, None]
        x[-88:] *= np.linspace(1, 0, 88)[:, None]
        # Choose the most pronounced subdivisions across all bars for the pads.
        # The full sequence still plays every subdivision, including rests.
        blocks = np.array_split(x, bars * 16)
        strengths = [np.sqrt(np.mean(b*b)) for b in blocks]
        pads = sorted(np.argsort(strengths)[-16:].tolist())
        for p in pads:
            if strengths[p] < .002:
                raise ValueError((name,p,strengths[p]))
        table.extend(struct.pack("<4BIIfII", i+1, 60, 100, 1, len(pcm), len(x), 1., 0, 0))
        dither = rng.random(x.shape) - rng.random(x.shape)
        data = np.rint(x * 32767 + dither).astype("<i2").tobytes()
        pcm.extend(data)
        manifest.append(dict(name=name, category=category, bpm=bpm, bars=bars, samples=sources,
                             frames=len(x), pads=pads, sha256=hashlib.sha256(data).hexdigest()))
        rows.append(f'    scene("{name}   {bpm} bpm", "{category}", {bpm}., {bars}, {pads}),')
        labels.append(json.dumps([f"Bar {p//16+1}  {p%16//4+1}.{p%4+1}" for p in pads]))
    assert len({row["sha256"] for row in manifest}) == len(bank)
    code = "// Generated by scripts/prepare-breaks-bank.py. Keep program order stable.\n"
    code += "#[rustfmt::skip]\npub const PRESETS:&[Preset]=&[\n"+"\n".join(rows)+"\n];\n"
    code += "#[cfg(windows)]\n#[rustfmt::skip]\npub static CAPTIONS:[[&str;16];PRESETS.len()]=[\n"+",\n".join(labels)+"\n];\n"
    source = ROOT / "plugins/noctave-breaks/src/loops.rs"
    if not source.exists() or source.read_text() != code:
        source.write_text(code)
    (OUT/"Breaks.pcm").write_bytes(struct.pack("<8sII", b"NCTBRK01", RATE, len(bank))+table+pcm)
    (OUT/"breaks-bank.json").write_text(json.dumps(manifest, indent=2))
    print(len(bank), "breaks", len(pcm), "PCM bytes")


if __name__ == "__main__":
    build()
