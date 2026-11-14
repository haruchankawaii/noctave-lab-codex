"""Pinned publisher models for local and Colab instrument transcription."""
from __future__ import annotations

from contextlib import contextmanager
import hashlib
import os
from pathlib import Path
import time
import urllib.request

PIANO_NAME = "CRNN_note_F1=0.9677_pedal_F1=0.9186.pth"
ASSETS = {
    PIANO_NAME: {
        "url": "https://zenodo.org/records/4034264/files/CRNN_note_F1%3D0.9677_pedal_F1%3D0.9186.pth?download=1",
        "size": 171966578,
        "sha256": "c3fa9730725bf4a762f1c14bc80cd5986eacda01b026f5a4a2525cd607876141",
    },
    "basic-pitch.onnx": {
        "url": "https://raw.githubusercontent.com/spotify/basic-pitch/v0.4.0/basic_pitch/saved_models/icassp_2022/nmp.onnx",
        "size": 230444,
        "sha256": "2c3c1d144bfa61ad236e92e169c13535c880469a12a047d4e73451f2c059a0ec",
    },
}


class AssetError(RuntimeError):
    pass


def digest(path, check_cancel=lambda: None):
    result = hashlib.sha256()
    with Path(path).open("rb") as stream:
        while block := stream.read(1024 * 1024):
            check_cancel()
            result.update(block)
    return result.hexdigest()


@contextmanager
def directory_lock(directory):
    directory = Path(directory).resolve()
    directory.mkdir(parents=True, exist_ok=True)
    target = directory / ".lock"
    if target.is_symlink():
        raise AssetError("Model or job lock cannot be a symbolic link.")
    with target.open("a+b") as stream:
        stream.seek(0)
        if not stream.read(1):
            stream.write(b"0")
            stream.flush()
        stream.seek(0)
        try:
            if os.name == "nt":
                import msvcrt
                msvcrt.locking(stream.fileno(), msvcrt.LK_NBLCK, 1)
            else:
                import fcntl
                fcntl.flock(stream.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
        except OSError as error:
            raise AssetError("Another transcription job is using this folder.") from error
        try:
            yield directory
        finally:
            stream.seek(0)
            if os.name == "nt":
                msvcrt.locking(stream.fileno(), msvcrt.LK_UNLCK, 1)
            else:
                fcntl.flock(stream.fileno(), fcntl.LOCK_UN)


def _target(directory, name):
    path = directory / name
    if path.is_symlink() or (path.exists() and not path.is_file()):
        raise AssetError(f"Invalid model asset {name}; choose a fresh cache folder.")
    return path


def verify_present(directory, check_cancel=lambda: None):
    directory = Path(directory).resolve()
    for name, metadata in ASSETS.items():
        check_cancel()
        target = _target(directory, name)
        if (not target.is_file() or target.stat().st_size != metadata["size"]
                or digest(target, check_cancel) != metadata["sha256"]):
            raise AssetError(f"Missing or invalid transcription model: {name}. Prepare the runtime first.")
    return directory


def verify_assets(directory, progress=lambda event: None, check_cancel=lambda: None):
    total = sum(asset["size"] for asset in ASSETS.values())
    done = 0
    with directory_lock(directory) as directory:
        for name, metadata in ASSETS.items():
            check_cancel()
            target = _target(directory, name)
            progress({"phase": "assets", "percent": 100 * done / total,
                      "message": f"Checking {name}"})
            if target.exists():
                if target.stat().st_size != metadata["size"] or digest(target, check_cancel) != metadata["sha256"]:
                    raise AssetError(f"Model verification failed: {name}. Choose a fresh cache folder.")
            else:
                partial = _target(directory, name + ".part")
                have = partial.stat().st_size if partial.exists() else 0
                if have > metadata["size"]:
                    raise AssetError(f"Oversized incomplete model {name}; choose a fresh cache folder.")
                if have < metadata["size"]:
                    headers = {"User-Agent": "Noctave-Audio-To-MIDI/1.0"}
                    if have:
                        headers["Range"] = f"bytes={have}-"
                    request = urllib.request.Request(metadata["url"], headers=headers)
                    with urllib.request.urlopen(request, timeout=30) as response:
                        append = have > 0 and response.status == 206
                        if append and response.headers.get("Content-Range") != f"bytes {have}-{metadata['size'] - 1}/{metadata['size']}":
                            raise AssetError(f"Unexpected partial download for {name}.")
                        if not append:
                            have = 0
                            if response.status != 200:
                                raise AssetError(f"Unexpected model download status for {name}.")
                        last = 0.0
                        with partial.open("ab" if append else "wb") as output:
                            while block := response.read(256 * 1024):
                                check_cancel()
                                have += len(block)
                                if have > metadata["size"]:
                                    raise AssetError(f"Unexpected model size for {name}.")
                                output.write(block)
                                now = time.monotonic()
                                if now - last >= 0.2:
                                    progress({"phase": "assets", "percent": 100 * (done + have) / total,
                                              "message": f"Downloading {name}", "bytes_done": done + have,
                                              "bytes_total": total})
                                    last = now
                            output.flush()
                            os.fsync(output.fileno())
                if partial.stat().st_size != metadata["size"] or digest(partial, check_cancel) != metadata["sha256"]:
                    raise AssetError(f"Model verification failed: {name}.")
                partial.replace(target)
            done += metadata["size"]
            progress({"phase": "assets", "percent": 100 * done / total,
                      "message": f"Verified {name}", "bytes_done": done, "bytes_total": total})
    return directory
