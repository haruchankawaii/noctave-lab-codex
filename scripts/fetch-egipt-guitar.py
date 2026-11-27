"""Read selected mono DI recordings from the versioned public EG-IPT ZIP."""

from concurrent.futures import ThreadPoolExecutor
import io
from pathlib import Path
import shutil
import struct
import time
import urllib.request
import zipfile
import zlib


CACHE = Path(__file__).resolve().parents[1] / "target" / "guitar-bank" / "egipt"
URL = "https://zenodo.org/records/15205644/files/EG-IPT.zip?download=1"
LENGTH = 23_757_983_313
DIRECTORY_AT = 23_741_203_027
DIRECTORY_SIZE = 16_780_188
PICKUPS = ("HB-bridge", "HB-neck")
TECHNIQUES = ("ordinario", "hammer-on", "pull-off")


def fetch_range(first, last, target):
    size = last - first + 1
    if target.is_file() and target.stat().st_size == size:
        return target
    expected = f"bytes {first}-{last}/{LENGTH}"
    part = target.with_suffix(".part")
    for attempt in range(3):
        request = urllib.request.Request(URL, headers={"Range": f"bytes={first}-{last}"})
        try:
            with urllib.request.urlopen(request, timeout=100) as response:
                if response.status != 206 or response.headers.get("Content-Range") != expected:
                    raise ValueError(f"EG-IPT returned an unexpected range for {target.name}")
                with part.open("wb") as output:
                    shutil.copyfileobj(response, output, 256 * 1024)
            if part.stat().st_size != size:
                raise OSError(f"Incomplete EG-IPT range for {target.name}")
            part.replace(target)
            return target
        except OSError:
            if attempt == 2:
                raise
            time.sleep(2**attempt)
        finally:
            part.unlink(missing_ok=True)


def directories():
    catalog = fetch_range(DIRECTORY_AT, LENGTH - 1, CACHE / "directory.zip")
    groups = {(pickup, technique): [] for pickup in PICKUPS for technique in TECHNIQUES}
    with zipfile.ZipFile(catalog) as archive:
        for entry in archive.infolist():
            parts = entry.filename.split("/")
            if len(parts) != 5 or parts[0] != "EG-IPT" or parts[2] != "DI" or not parts[4].endswith("_DI.wav"):
                continue
            entries = groups.get((parts[1], parts[3]))
            if entries is not None:
                entries.append(entry)
    return groups


def unpack(group):
    (pickup, technique), entries = group
    expected = 138 if technique == "ordinario" else 360
    if len(entries) != expected:
        raise ValueError(f"EG-IPT {pickup}/{technique}: expected {expected} recordings, found {len(entries)}")
    folder = CACHE / pickup / technique
    folder.mkdir(parents=True, exist_ok=True)
    pending = [entry for entry in entries if not (folder / entry.filename.rsplit("/", 1)[-1]).is_file()]
    if not pending:
        return
    start = min(entry.header_offset for entry in entries) + DIRECTORY_AT
    end = max(entry.header_offset + entry.compress_size + 1024 for entry in entries) + DIRECTORY_AT
    data = fetch_range(start, end - 1, CACHE / f"{pickup}-{technique}.zip-range")
    with data.open("rb") as recording:
        for entry in pending:
            recording.seek(entry.header_offset + DIRECTORY_AT - start)
            header = recording.read(30)
            if header[:4] != b"PK\x03\x04":
                raise ValueError(f"Invalid ZIP header for {entry.filename}")
            name, extra = struct.unpack_from("<HH", header, 26)
            recording.seek(name + extra, io.SEEK_CUR)
            content = recording.read(entry.compress_size)
            if entry.compress_type == zipfile.ZIP_DEFLATED:
                content = zlib.decompress(content, wbits=-15)
            elif entry.compress_type != zipfile.ZIP_STORED:
                raise ValueError(f"Unknown ZIP codec for {entry.filename}")
            if len(content) != entry.file_size or zlib.crc32(content) != entry.CRC:
                raise ValueError(f"EG-IPT checksum failed for {entry.filename}")
            dest = folder / entry.filename.rsplit("/", 1)[-1]
            temp = dest.with_suffix(".part")
            temp.write_bytes(content)
            temp.replace(dest)
    print(f"{pickup} / {technique}: {expected} recordings", flush=True)


def fetch_recordings():
    CACHE.mkdir(parents=True, exist_ok=True)
    with ThreadPoolExecutor(max_workers=3) as workers:
        for _ in workers.map(unpack, directories().items()):
            pass
    return CACHE


if __name__ == "__main__":
    fetch_recordings()
