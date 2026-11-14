"""Download and measure analysis-only CC0 acoustic drum references.

Requires Python 3.12, NumPy, SciPy, Requests, and FFmpeg/FFprobe on PATH.
Importing this module performs no network or filesystem operations. The
recordings are never used by Noctave's runtime or bundled into its package.
"""
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import argparse
import hashlib
import json
import re
import subprocess

import numpy as np
from scipy.signal import find_peaks, stft

REVISION = "9f04cf9a734527edfbb0a4eee1f674e45bbf71bc"
RAW_BASE = f"https://raw.githubusercontent.com/sfzinstruments/virtuosity_drums/{REVISION}/"
BANDS = [20, 200, 500, 1000, 2000, 4000, 8000, 16000, 24000]
DEFAULT_OUTPUT = Path(__file__).resolve().parents[1] / ".validation/drum-v2-references"
FAMILIES = [
    ("Kick", "kickmic", "kick", "snoff"),
    ("KickOverhead", "oh", "kick", "snoff"),
    ("Snare", "mid", "snare", "center"),
    ("SnareClose", "snaremic", "snare", "center"),
    ("LowTom", "mid", "ltom", "center"),
    ("HighTom", "mid", "htom", "center"),
    ("ClosedHat", "mid", "hh", "closed"),
    ("OpenHat", "mid", "hh", "open"),
    ("PedalHat", "mid", "hh", "pedal"),
    ("Crash", "mid", "crash", "crash"),
    ("Ride", "mid", "ride", "ride"),
    ("RideBell", "mid", "ride", "bell"),
]


def get_bytes(path):
    import requests
    response = requests.get(RAW_BASE + path, timeout=60)
    response.raise_for_status()
    return response.content


def decode_audio(path):
    """Return frames x channels float64 PCM and the file's actual sample rate."""
    meta = json.loads(subprocess.check_output([
        "ffprobe", "-v", "quiet", "-print_format", "json", "-show_streams", str(path)
    ]))["streams"][0]
    rate = int(meta["sample_rate"])
    channels = int(meta["channels"])
    raw = subprocess.check_output([
        "ffmpeg", "-v", "error", "-i", str(path), "-f", "f32le", "-acodec", "pcm_f32le", "-"
    ])
    pcm = np.frombuffer(raw, dtype="<f4").reshape(-1, channels).astype(np.float64)
    if not len(pcm) or not np.isfinite(pcm).all():
        raise ValueError(f"Empty or non-finite audio: {path}")
    return pcm, rate


def align_mono(pcm, rate):
    """Center DC and align at 8% of 1ms RMS maximum, with 2ms pre-onset."""
    mono = pcm.mean(axis=1) if pcm.ndim == 2 else pcm.copy()
    mono = mono - mono.mean()
    frame = max(1, int(rate * .001))
    env = np.sqrt(np.maximum(0, np.convolve(mono * mono, np.ones(frame) / frame, mode="same")))
    if env.max() < 1e-14:
        raise ValueError("Cannot measure silent audio")
    onset = max(0, int(np.argmax(env > env.max() * .08)) - int(rate * .002))
    return mono[onset:], onset


def spectral(mono, rate, begin, end):
    samples = mono[int(rate * begin):int(rate * end)]
    if len(samples) < 128:
        return {}
    size = min(8192, max(128, 2 ** int(np.floor(np.log2(len(samples))))))
    frequencies, _, spectrum = stft(
        samples, rate, window="hann", nperseg=size, noverlap=size * 3 // 4,
        boundary=None, padded=False
    )
    power = np.mean(abs(spectrum) ** 2, axis=1)
    power[frequencies < 20] = 0
    total = float(power.sum())
    magnitude = np.sqrt(power)
    peaks, _ = find_peaks(
        10 * np.log10(power + 1e-30),
        distance=max(1, int(18 / (rate / size))), prominence=6
    )
    peaks = sorted(
        [index for index in peaks if power[index] > power.max() * .003],
        key=lambda index: -power[index]
    )
    return {
        "power_centroid_hz": float((frequencies * power).sum() / max(total, 1e-30)),
        "magnitude_centroid_hz": float((frequencies * magnitude).sum() / max(magnitude.sum(), 1e-30)),
        "bands_energy": [
            float(power[(frequencies >= low) & (frequencies < high)].sum() / max(total, 1e-30))
            for low, high in zip(BANDS[:-1], BANDS[1:])
        ],
        "dominant_peaks_hz_db": [
            [float(frequencies[index]), float(10 * np.log10(power[index] / power.max()))]
            for index in peaks[:24]
        ],
        "prominent_peak_count": len(peaks),
    }


def measure_pcm(pcm, rate, normalize_rms=False):
    mono, onset = align_mono(pcm, rate)
    window = mono[:min(len(mono), int(rate * 1.5))]
    source_rms = float(np.sqrt(np.mean(window * window)))
    if normalize_rms:
        mono = mono / max(source_rms, 1e-30)
    block = max(1, int(rate * .005))
    if len(mono) < block:
        raise ValueError("Audio is shorter than one envelope frame")
    rms = np.sqrt(np.mean(mono[:len(mono) // block * block].reshape(-1, block) ** 2, axis=1))
    peak = int(np.argmax(rms))
    db = 20 * np.log10(rms / max(rms.max(), 1e-30) + 1e-30)
    times = np.arange(len(rms)) * .005
    fit = (times > times[peak] + .015) & (db < -5) & (db > -35) & (times < 3)
    slope = float(np.polyfit(times[fit], db[fit], 1)[0]) if fit.sum() > 4 else 0
    crossings = {}
    for threshold in [-10, -20, -30]:
        after = np.where((times > times[peak]) & (db < threshold))[0]
        crossings[str(threshold)] = float(times[after[0]]) if len(after) else None
    stages = {
        name: spectral(mono, rate, begin, end)
        for name, begin, end in [
            ("attack", 0, .04), ("body", .015, .3), ("tail", .3, min(1.5, len(mono) / rate))
        ]
    }
    return {
        "sample_rate": rate,
        "channels": pcm.shape[1] if pcm.ndim == 2 else 1,
        "duration_s": len(mono) / rate,
        "onset_source_ms": onset / rate * 1000,
        "source_rms_first_1p5_seconds": source_rms,
        "rms_normalized": normalize_rms,
        "peak_5ms_rms_time_ms": peak * 5,
        "relative_rms_10ms_100ms_500ms_db": [
            float(db[min(len(db) - 1, int(time / .005))]) for time in [.01, .1, .5]
        ],
        "first_decay_crossings_seconds": crossings,
        "estimated_t60_from_minus5_to35_db": -60 / slope if slope < 0 else None,
        "stages": stages,
    }


def main():
    import requests
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=DEFAULT_OUTPUT)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    response = requests.get(
        f"https://api.github.com/repos/sfzinstruments/virtuosity_drums/git/trees/{REVISION}?recursive=1",
        timeout=60
    )
    response.raise_for_status()
    files = {item["path"]: item for item in response.json()["tree"] if item["type"] == "blob"}
    license_data = get_bytes("LICENSE")
    if b"CC0 1.0 Universal" not in license_data:
        raise ValueError("Pinned reference license was not CC0")
    (args.output / "LICENSE-CC0.txt").write_bytes(license_data)
    selected = []
    for piece, microphone, family, articulation in FAMILIES:
        pattern = re.compile(
            rf"^Samples/{microphone}/{family}/{microphone}_{family}_{articulation}_vl(\d+)(?:_rr1)?\.flac$"
        )
        candidates = sorted(
            (int(match.group(1)), path)
            for path in files if (match := pattern.match(path))
        )
        if not candidates:
            raise ValueError(f"No isolated references for {piece}")
        indices = sorted(set([len(candidates) // 5, len(candidates) // 2, len(candidates) - 1]))
        for level, index in zip(["soft", "medium", "hard"], indices):
            layer, path = candidates[index]
            selected.append({
                "piece": piece, "level": level, "velocity_layer": layer,
                "source_path": path, "url": RAW_BASE + path, "bytes": files[path]["size"],
            })

    def download(item):
        path = args.output / Path(item["source_path"]).name
        if not path.exists():
            path.write_bytes(get_bytes(item["source_path"]))
        data = path.read_bytes()
        if len(data) != item["bytes"]:
            raise ValueError(f"Cached/downloaded reference size mismatch: {path}")
        return {**item, "local_path": str(path.resolve()), "sha256": hashlib.sha256(data).hexdigest()}

    with ThreadPoolExecutor(max_workers=6) as pool:
        downloaded = list(pool.map(download, selected))
    analyzed = []
    for item in downloaded:
        pcm, rate = decode_audio(item["local_path"])
        metrics = measure_pcm(pcm, rate)
        analyzed.append({**item, "metrics": metrics})
        print(item["piece"], item["level"], "body power centroid Hz", round(metrics["stages"]["body"]["power_centroid_hz"]), flush=True)
    manifest = {
        "source": "Virtuosity Drums by Versilian Studios and Karoryfer Samples, performer Austin McMahon",
        "source_page": "https://versilian-studios.com/virtuosity-drums/",
        "repository": "https://github.com/sfzinstruments/virtuosity_drums",
        "revision": REVISION, "license": "CC0-1.0", "license_url": RAW_BASE + "LICENSE",
        "usage": "Analysis-only isolated acoustic hits; no PCM playback shipped in Noctave",
        "band_edges_hz": BANDS,
        "metrics_note": "Single jazz kit; microphone, room, stand, velocity-layer and finite FFT resolution influence results. Measurements do not establish subjective realism.",
        "download_bytes": sum(item["bytes"] for item in downloaded), "files": analyzed,
    }
    manifest_path = args.output / "manifest-and-metrics.json"
    manifest_path.write_text(json.dumps(manifest, indent=2, allow_nan=False), encoding="utf-8")
    print("Saved", manifest_path.resolve(), "bytes", manifest["download_bytes"], flush=True)


if __name__ == "__main__":
    main()
