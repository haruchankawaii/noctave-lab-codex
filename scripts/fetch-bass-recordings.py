"""Read the required PCM recordings from Karoryfer's versioned CC0 release."""

from concurrent.futures import ThreadPoolExecutor
import hashlib
import io
from pathlib import Path
import shutil
import time
import urllib.request
import zipfile


CACHE = Path(__file__).resolve().parents[1] / "target" / "bass-bank"
URL = (
    "https://github.com/sfzinstruments/karoryfer.black-and-blue-basses/"
    "releases/download/v1.002/Black_And_Blue_Basses_1002.zip"
)
LENGTH = 1_008_690_586
DIRECTORY_AT = LENGTH - 1_048_576
DIRECTORY_SHA256 = "db0f0fed6476f07dfe5fc4b90603bb634bff2373b500971a6b442e2d447251a4"
CHUNK = 16 * 1024 * 1024
INCLUDED = {
    "Samples/darkblack/reg": 3,
    "Samples/babyblue/reg": 4,
    "Samples/darkblack/stac": 3,
    "Samples/darkblack/ghost": 2,
    "Samples/darkblack/rel": 2,
}


def download(first, end, path):
    size = end - first
    if path.is_file() and path.stat().st_size == size:
        return path
    part = path.with_suffix(".part")
    interval = f"bytes {first}-{end - 1}/{LENGTH}"
    for attempt in range(4):
        request = urllib.request.Request(
            f"{URL}?noctave_range={first}-{end - 1}",
            headers={"Range": f"bytes={first}-{end - 1}", "User-Agent": "NoctaveLab-Assets/1"},
        )
        try:
            with urllib.request.urlopen(request, timeout=55) as response:
                if response.status != 206 or response.headers.get("Content-Range") != interval:
                    raise OSError(f"Unexpected Karoryfer archive response for {path.name}")
                with part.open("wb") as output:
                    shutil.copyfileobj(response, output, 256 * 1024)
            if part.stat().st_size != size:
                raise OSError(f"Incomplete Karoryfer archive range for {path.name}")
            part.replace(path)
            return path
        except OSError:
            if attempt == 3:
                raise
            time.sleep(2**attempt)
        finally:
            part.unlink(missing_ok=True)


class ArchiveRanges(io.RawIOBase):
    def __init__(self):
        self.position = 0
        self.chunk = None
        self.index = -1

    @staticmethod
    def fetch(index):
        first = index * CHUNK
        return download(first, min(LENGTH, first + CHUNK), CACHE / f"karoryfer-{index:02}.zip-range")

    def seekable(self):
        return True

    def readable(self):
        return True

    def tell(self):
        return self.position

    def seek(self, offset, whence=io.SEEK_SET):
        self.position = (0, self.position, LENGTH)[whence] + offset
        if self.position < 0:
            raise OSError("Cannot seek before the archive")
        return self.position

    def read(self, count=-1):
        available = max(0, LENGTH - self.position)
        pending = available if count < 0 else min(available, count)
        result = bytearray()
        while pending:
            index, offset = divmod(self.position, CHUNK)
            if index != self.index:
                if self.chunk is not None:
                    self.chunk.close()
                self.chunk = self.fetch(index).open("rb")
                self.index = index
            amount = min(pending, CHUNK - offset)
            self.chunk.seek(offset)
            result.extend(self.chunk.read(amount))
            self.position += amount
            pending -= amount
        return bytes(result)

    def close(self):
        if self.chunk is not None:
            self.chunk.close()
        super().close()


def chosen(info):
    path = Path(info.filename)
    maximum = INCLUDED.get(path.parent.as_posix())
    if maximum is None or path.suffix != ".wav":
        return False
    return int(path.stem.rsplit("_rr", 1)[1]) <= maximum


def fetch_recordings():
    CACHE.mkdir(parents=True, exist_ok=True)
    source = CACHE / "karoryfer"
    directory = download(DIRECTORY_AT, LENGTH, CACHE / "black-blue-central.zip")
    if hashlib.sha256(directory.read_bytes()).hexdigest() != DIRECTORY_SHA256:
        raise ValueError("Karoryfer archive directory checksum changed")
    with zipfile.ZipFile(directory) as catalog:
        if len(catalog.infolist()) != 2311:
            raise ValueError("Unexpected Karoryfer bank directory")
        names = [
            info
            for info in catalog.infolist()
            if chosen(info) or info.filename == "license"
        ]
    missing = [info for info in names if not (source / info.filename).is_file()]
    if missing:
        blocks = set()
        for info in missing:
            start = DIRECTORY_AT + info.header_offset
            end = min(LENGTH - 1, start + info.compress_size + 1024)
            blocks.update(range(start // CHUNK, end // CHUNK + 1))
        blocks.add((LENGTH - 1) // CHUNK)
        print(f"Fetching {len(blocks)} Karoryfer archive ranges", flush=True)
        with ThreadPoolExecutor(max_workers=6) as pool:
            for _ in pool.map(ArchiveRanges.fetch, sorted(blocks)):
                pass
        with ArchiveRanges() as reader, zipfile.ZipFile(reader) as archive:
            for info in missing:
                dest = source / info.filename
                dest.parent.mkdir(parents=True, exist_ok=True)
                pending = dest.with_suffix(".part")
                # ZipFile checks the original release CRC before a file is published.
                pending.write_bytes(archive.read(info.filename))
                pending.replace(dest)
    print(f"Available Karoryfer source recordings: {sum(chosen(info) for info in names)}", flush=True)
    return source


if __name__ == "__main__":
    fetch_recordings()
