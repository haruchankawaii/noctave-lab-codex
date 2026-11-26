"""Pack the pinned CC BY Salamander recordings into the piano's PCM bank."""

from concurrent.futures import ThreadPoolExecutor
from hashlib import file_digest
from pathlib import Path
from struct import Struct
from urllib.request import urlopen
from zipfile import ZipFile
import re
import shutil
import subprocess


ROOT = Path(__file__).resolve().parent.parent
CACHE = ROOT / "target" / "piano-bank"
REVISION = "3382bf9496bba2486f5ab0de55a264d1dfc38404"
ARCHIVE_SHA256 = "4f64bc2dadf2eb893e7fb824c2982c03962025e1c82ab9e593e2f7269c50a476"
SOURCE = f"https://codeload.github.com/sfzinstruments/SalamanderGrandPiano/zip/{REVISION}"
ARCHIVE = CACHE / f"SalamanderGrandPiano-{REVISION}.zip"
BANK = CACHE / "Concert Grand.pcm"
LICENSE = CACHE / "Salamander-License.txt"
HEADER = Struct("<8sII")
ENTRY = Struct("<BBBBQI")
PITCH = {"C": 0, "D": 2, "E": 4, "F": 5, "G": 7, "A": 9, "B": 11}


def piano_key(letter, sharp, octave):
    return 12 * (int(octave) + 1) + PITCH[letter] + bool(sharp)


def sample_id(name):
    if match := re.fullmatch(r"([A-G])(#?)(\d)v(\d+)\.flac", name):
        return 0, piano_key(*match.groups()[:3]), int(match[4]) - 1
    if match := re.fullmatch(r"rel(\d+)\.flac", name):
        return 1, int(match[1]) + 20, 0
    if match := re.fullmatch(r"harm(V3|[SL])([A-G])(#?)(\d)\.flac", name):
        return 2, piano_key(*match.groups()[1:]), ("V3", "S", "L").index(match[1])
    if match := re.fullmatch(r"pedal([UD])([12])\.flac", name):
        return 3, int(match[1] == "D"), int(match[2]) - 1
    raise ValueError(f"Unknown recording {name}")


def attack_offset(pcm):
    # Leave one millisecond before the first sustained onset. The PCM after
    # that position is the original 24-bit recording.
    scan = min(len(pcm) // 6, 14_400)
    level = []
    for start in range(0, scan - 31, 32):
        peak = 0
        for frame in range(start, start + 32):
            at = frame * 6
            peak += sum(abs(int.from_bytes(pcm[i:i + 3], "little", signed=True))
                        for i in (at, at + 3))
        level.append(peak / 64)
    gate = max(150, max(level, default=0) * 0.004)
    first = next((i for i, (a, b) in enumerate(zip(level, level[1:]))
                  if a > gate and b > gate), 0)
    return max(0, first * 32 - 48) * 6


def decode(row):
    (kind, key, layer), source = row
    pcm = subprocess.run(
        ["ffmpeg", "-v", "error", "-threads", "1", "-f", "flac", "-i", "pipe:0",
         "-ar", "48000", "-ac", "2", "-c:a", "pcm_s24le", "-f", "s24le", "pipe:1"],
        input=source, capture_output=True, check=True, timeout=90,
    ).stdout
    if len(pcm) < 24 or len(pcm) % 6:
        raise ValueError(f"Invalid decoded recording {kind}/{key}/{layer}")
    if kind == 0:
        pcm = pcm[attack_offset(pcm):]
    return (kind, key, layer), pcm


def pack():
    CACHE.mkdir(parents=True, exist_ok=True)
    if BANK.is_file() and LICENSE.is_file():
        with BANK.open("rb") as ready:
            if ready.read(16) == HEADER.pack(b"NCTPNO01", 48_000, 641):
                print(BANK)
                return
    if not ARCHIVE.is_file():
        partial = ARCHIVE.with_suffix(".zip.part")
        with urlopen(SOURCE, timeout=60) as response, partial.open("wb") as output:
            shutil.copyfileobj(response, output)
        partial.replace(ARCHIVE)
    with ARCHIVE.open("rb") as source:
        if file_digest(source, "sha256").hexdigest() != ARCHIVE_SHA256:
            raise ValueError(f"Salamander archive checksum mismatch: {ARCHIVE}")
    temporary = BANK.with_suffix(".pcm.part")
    with ZipFile(ARCHIVE) as archive, temporary.open("wb") as output, ThreadPoolExecutor(6) as pool:
        entries = sorted(
            (sample_id(Path(name).name), name) for name in archive.namelist()
            if "/Samples/" in name and name.endswith(".flac")
        )
        ids = {index for index, _ in entries}
        expected_notes = {(0, key, layer) for key in range(21, 109, 3) for layer in range(16)}
        if len(entries) != 641 or len(ids) != len(entries) or not expected_notes.issubset(ids):
            raise ValueError("Salamander archive is missing part of its sample map")
        output.write(HEADER.pack(b"NCTPNO01", 48_000, len(entries)))
        output.write(bytes(len(entries) * ENTRY.size))
        metadata = bytearray()
        for start in range(0, len(entries), 12):
            batch = [(index, archive.read(name)) for index, name in entries[start:start + 12]]
            for (kind, key, layer), pcm in pool.map(decode, batch):
                metadata += ENTRY.pack(kind, key, layer, 0, output.tell(), len(pcm) // 6)
                output.write(pcm)
        output.seek(HEADER.size)
        output.write(metadata)
        LICENSE.write_bytes(archive.read(next(name for name in archive.namelist() if name.endswith("/LICENSE"))))
    temporary.replace(BANK)
    print(BANK)


if __name__ == "__main__":
    pack()
