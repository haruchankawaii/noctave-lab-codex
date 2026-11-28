"""Fetch selected entries from the public, versioned vocal recordings."""

from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass
import hashlib
import io
import os
from pathlib import Path
import subprocess
from urllib.parse import quote
from zipfile import ZipFile


WORK = Path(__file__).resolve().parents[1] / "target/voices-bank"
CHUNK = 4 * 1024 * 1024
TAIL = 1024 * 1024
HADZI_REV = "fac6461ee4c7f498b23246eced644616fa58d2ec"
HADZI_SUM = "87553561fbd969365dd37a0c58b9452fa2ee54dc5a262ba88f8d1c215d770d8a"


@dataclass(frozen=True)
class Release:
    name: str
    record: int
    file: str
    size: int
    directory_sum: str

    @property
    def url(self):
        return f"https://zenodo.org/api/records/{self.record}/files/{quote(self.file)}/content"


VOCALSET = Release("vocalset", 1442513, "VocalSet11.zip", 2_077_243_579,
                   "163842a025eabaf443478c588826d1486b7a1db2bc3a6eaa2894b92e55e04f4f")
CHORAL = Release("choral", 1286570, "ChoralSingingDataset.zip", 937_271_311,
                 "3567bd755eed7d978e827cdd5a1d0de19fe8d1ae3c0bfff4a6cbfaa892fda74d")


def fetch(url, path, arguments=()):
    curl = "curl.exe" if os.name == "nt" else "curl"
    subprocess.run([curl, "--fail", "--location", "--silent", "--show-error", "--retry", "2",
                    "--connect-timeout", "15", "--max-time", "180", *arguments,
                    "--output", str(path), url], check=True)


def range_file(release, first, stop, path):
    length = stop - first
    if path.is_file() and path.stat().st_size == length:
        return path
    part = path.with_suffix(".pending")
    header = path.with_suffix(".headers")
    try:
        span = f"{first}-{stop - 1}"
        fetch(f"{release.url}?noctave={release.name}-{span}", part,
              ("--range", span, "--dump-header", str(header)))
        lines = {line.lower().strip() for line in header.read_text(encoding="latin-1").splitlines()}
        if f"content-range: bytes {span}/{release.size}" not in lines or part.stat().st_size != length:
            raise OSError(f"Incorrect archive response for {release.name} bytes {span}")
        part.replace(path)
    finally:
        part.unlink(missing_ok=True)
        header.unlink(missing_ok=True)
    return path


class Ranges(io.RawIOBase):
    def __init__(self, release):
        self.release = release
        self.position = 0
        self.index = -1
        self.chunk = None

    def chunk_path(self, index):
        first = index * CHUNK
        return range_file(self.release, first, min(self.release.size, first + CHUNK),
                          WORK / f"{self.release.name}-{index:04}.partzip")

    def seekable(self):
        return True

    def readable(self):
        return True

    def tell(self):
        return self.position

    def seek(self, offset, whence=io.SEEK_SET):
        position = (0, self.position, self.release.size)[whence] + offset
        if position < 0:
            raise OSError("Cannot seek before the archive")
        self.position = position
        return self.position

    def read(self, count=-1):
        available = max(0, self.release.size - self.position)
        pending = available if count < 0 else min(available, count)
        data = bytearray()
        while pending:
            index, offset = divmod(self.position, CHUNK)
            if index != self.index:
                if self.chunk is not None:
                    self.chunk.close()
                self.chunk = self.chunk_path(index).open("rb")
                self.index = index
            amount = min(pending, CHUNK - offset)
            self.chunk.seek(offset)
            data.extend(self.chunk.read(amount))
            self.position += amount
            pending -= amount
        return bytes(data)

    def close(self):
        if self.chunk is not None:
            self.chunk.close()
        super().close()


def select_vocalset(name):
    parts = name.split("/")
    if len(parts) != 5 or parts[0] != "FULL" or not parts[-1].endswith(".wav"):
        return False
    return (
        parts[2] == "long_tones" and parts[3] in ("straight", "pp", "forte", "inhaled")
        or parts[2] == "scales" and parts[3] in ("straight", "slow_piano", "breathy", "vibrato")
    )


def select_choral(name):
    return name.startswith("ChoralSingingDataset/Locus Iste/") and name.endswith(".wav")


def selected_release(release, selector):
    tail = release.size - TAIL
    directory = range_file(release, tail, release.size, WORK / f"{release.name}-tail.zip")
    if hashlib.sha256(directory.read_bytes()).hexdigest() != release.directory_sum:
        raise ValueError(f"{release.name} archive directory checksum changed")
    with ZipFile(directory) as archive:
        entries = [item for item in archive.infolist() if selector(item.filename)]
    if not entries:
        raise ValueError(f"No matching entries in {release.name}")
    return entries


def fetch_release(release, selector):
    entries = selected_release(release, selector)
    tail = release.size - TAIL
    indices = {(release.size - 1) // CHUNK}
    for entry in entries:
        start = tail + entry.header_offset
        last = min(release.size - 1, start + entry.compress_size + 2048)
        indices.update(range(start // CHUNK, last // CHUNK + 1))
    with Ranges(release) as remote, ThreadPoolExecutor(max_workers=10) as pool:
        print(f"{release.name}: {len(entries)} recordings across {len(indices)} archive ranges", flush=True)
        for step, _ in enumerate(pool.map(remote.chunk_path, sorted(indices)), 1):
            if step % 35 == 0 or step == len(indices):
                print(f"{release.name} ranges ready: {step}/{len(indices)}", flush=True)
    return [entry.filename for entry in entries]


def fetch_hadzi():
    archive = WORK / "hadzi.zip"
    def valid(path):
        if path.is_file():
            with path.open("rb") as file:
                return hashlib.file_digest(file, "sha256").hexdigest() == HADZI_SUM
        return False
    if not valid(archive):
        pending = archive.with_suffix(".pending")
        try:
            fetch(f"https://codeload.github.com/sfzinstruments/legato_vocal_tutorial/zip/{HADZI_REV}", pending)
            if not valid(pending):
                raise ValueError("Hadzi-Fia archive checksum changed")
            pending.replace(archive)
        finally:
            pending.unlink(missing_ok=True)
    return archive


def fetch_all():
    WORK.mkdir(parents=True, exist_ok=True)
    with ThreadPoolExecutor(max_workers=3) as pool:
        vocalset = pool.submit(fetch_release, VOCALSET, select_vocalset)
        choral = pool.submit(fetch_release, CHORAL, select_choral)
        hadzi = pool.submit(fetch_hadzi)
        return vocalset.result(), choral.result(), hadzi.result()


if __name__ == "__main__":
    fetch_all()
