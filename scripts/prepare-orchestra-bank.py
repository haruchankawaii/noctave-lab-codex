"""Noctave Orchestra: build a reproducible, tuned bank of CC0 concert instruments.

Only public WAV files pinned to upstream Git objects are used. No font, sample
or executable is fetched by the VST itself. See the bundled recording credits.
"""
import argparse
from concurrent.futures import ThreadPoolExecutor, as_completed
import hashlib
import json
from pathlib import Path
import subprocess
from urllib.parse import quote

ROOT = Path(__file__).resolve().parents[1]
WORK = ROOT / "target/orchestra"
CACHE = WORK / "sources"
MANIFEST = Path(__file__).with_name("orchestra-recordings.json")
REPOS = {
    "vcsl": ("sgossner/VCSL", "c1ea7bcc3c7309650ab0da9d15c9cd1fbc4a4c7e"),
    "bass": ("sfzinstruments/karoryfer.meatbass", "ac9e859564bda286ab5ec672d00ff1aa2fef2895"),
}
RATE = 44100
BANK = WORK / "Gallery.pcm"


def source(row):
    return CACHE / (row["git"] + ".wav")


def verified(path, row):
    if not path.is_file() or path.stat().st_size != row["size"]:
        return False
    data = path.read_bytes()
    if hashlib.sha1(b"blob %d\0" % len(data) + data).hexdigest() != row["git"]:
        return False
    return not row.get("sha256") or hashlib.sha256(data).hexdigest() == row["sha256"]


def fetch(row):
    path = source(row)
    if not verified(path, row):
        repo, revision = REPOS[row["repo"]]
        url = f"https://raw.githubusercontent.com/{repo}/{revision}/{quote(row['path'])}"
        temp = path.with_suffix(".part")
        subprocess.run(["curl.exe", "--fail", "-sS", "--retry", "4", "--retry-delay", "2",
                        "--connect-timeout", "20", "--max-time", "120", "--location",
                        "--output", str(temp), url], check=True)
        if not verified(temp, row):
            raise ValueError(f"Source mismatch: {row['path']}")
        temp.replace(path)
    return hashlib.sha256(path.read_bytes()).hexdigest()


def download(rows):
    CACHE.mkdir(parents=True, exist_ok=True)
    seen = {item["git"]: item for item in rows}
    errors = []
    with ThreadPoolExecutor(max_workers=6) as pool:
        task = {pool.submit(fetch, r): r for r in seen.values()}
        for index, future in enumerate(as_completed(task), 1):
            row = task[future]
            try:
                row["sha256"] = future.result()
            except Exception as exc:
                print(row["path"], exc, flush=True)
                errors.append(row["path"])
            if index % 50 == 0 or index == len(task):
                print(f"Verified {index - len(errors)} of {len(task)} recordings", flush=True)
    if errors:
        raise RuntimeError(f"{len(errors)} recordings could not be verified")
    for row in rows:
        row["sha256"] = seen[row["git"]]["sha256"]


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--fetch-only", action="store_true")
    opts = parser.parse_args()
    recordings = json.loads(MANIFEST.read_text(encoding="utf-8"))
    download(recordings)
    if not opts.fetch_only:
        from orchestra_audio import build
        build([(row, source(row)) for row in recordings], BANK)
    else:
        (WORK / "verified.json").write_text(json.dumps(recordings, ensure_ascii=False, indent=1), encoding="utf-8")
