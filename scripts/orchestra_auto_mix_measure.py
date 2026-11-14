"""Independently inspect exported orchestral comparison WAVs without changing them.

Uses SoundFile/NumPy for PCM statistics and FFmpeg loudnorm's input measurements
for an independent BS.1770 loudness and oversampled true-peak cross-check. FFmpeg
output is discarded. No new gain, EQ, compression or normalization is applied
to any saved audio file. Install requirements in an isolated environment.
"""
from pathlib import Path
import argparse
import hashlib
import json
import re
import shutil
import subprocess

import numpy as np
import soundfile as sf


def db(value):
    return float(20 * np.log10(value)) if value > 0 else None


def finite_number(value):
    number = float(value)
    return number if np.isfinite(number) else None


def find_ffmpeg(explicit):
    if explicit:
        return explicit
    path = shutil.which("ffmpeg")
    if path:
        return path
    import imageio_ffmpeg
    return imageio_ffmpeg.get_ffmpeg_exe()


def measure(path, executable):
    pcm, rate = sf.read(path, dtype="float64", always_2d=True)
    if rate != 48_000 or pcm.shape[1] != 2 or not len(pcm):
        raise ValueError(f"Expected nonempty 48 kHz stereo WAV: {path}")
    if not np.isfinite(pcm).all():
        raise ValueError(f"Non-finite PCM: {path}")
    centered = pcm - pcm.mean(axis=0)
    lr_power = np.mean(centered ** 2, axis=0)
    correlation = (
        float(np.mean(centered[:, 0] * centered[:, 1]) / np.sqrt(lr_power.prod()))
        if lr_power.prod() > 1e-30 else None
    )
    mid, side = (pcm[:, 0] + pcm[:, 1]) * .5, (pcm[:, 0] - pcm[:, 1]) * .5
    mid_power, side_power = np.mean(mid ** 2), np.mean(side ** 2)
    peak = float(np.max(np.abs(pcm)))
    rms = float(np.sqrt(np.mean(pcm ** 2)))
    windows = pcm[:len(pcm) // 4_800 * 4_800].reshape(-1, 4_800, 2)
    window_rms = np.sqrt(np.mean(windows ** 2, axis=(1, 2)))
    active = window_rms[window_rms >= max(10 ** (-65 / 20), window_rms.max() * 10 ** (-25 / 20))]
    command = [
        executable, "-nostdin", "-hide_banner", "-nostats", "-i", str(path),
        "-af", "loudnorm=I=-23:TP=-1:LRA=7:print_format=json", "-f", "null", "-",
    ]
    completed = subprocess.run(command, capture_output=True, text=True, check=True)
    blocks = re.findall(r"\{\s*\"input_i\".*?\}", completed.stderr, re.S)
    if len(blocks) != 1:
        raise ValueError(f"Expected one FFmpeg loudness measurement: {path}")
    loudness = json.loads(blocks[0])
    return {
        "path": str(path.resolve()), "sha256": hashlib.sha256(path.read_bytes()).hexdigest(),
        "sample_rate": rate, "channels": pcm.shape[1], "frames": len(pcm),
        "duration_seconds": len(pcm) / rate, "sample_peak_dbfs": db(peak),
        "rms_dbfs": db(rms), "crest_db": db(peak / rms) if rms > 0 else None,
        "correlation": correlation, "side_energy_fraction": float(side_power / max(1e-30, mid_power + side_power)),
        "overrange_sample_count": int(np.count_nonzero(np.abs(pcm) > 1.0)),
        "overrange_frame_count": int(np.count_nonzero(np.any(np.abs(pcm) > 1.0, axis=1))),
        "active_window_rms_percentiles_dbfs": [db(value) for value in np.percentile(active, [10, 50, 90])] if len(active) else None,
        "ffmpeg_integrated_lufs": finite_number(loudness["input_i"]),
        "ffmpeg_true_peak_dbtp": finite_number(loudness["input_tp"]),
        "ffmpeg_loudness_range_lu": finite_number(loudness["input_lra"]),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("--ffmpeg")
    args = parser.parse_args()
    executable = find_ffmpeg(args.ffmpeg)
    paths = [args.directory / f"{name}-float.wav" for name in ("original", "natural", "punchy", "wide")]
    missing = [path for path in paths if not path.is_file()]
    if missing:
        parser.error(f"Missing comparison files: {missing}")
    destination = args.directory / "independent-measurements.json"
    if destination.exists():
        parser.error("Independent measurement output already exists; preserve the previous evidence")
    reports = [measure(path, executable) for path in paths]
    baseline = reports[0]
    for item in reports:
        item["delta_from_baseline"] = {
            key: item[key] - baseline[key]
            for key in ["ffmpeg_integrated_lufs", "ffmpeg_true_peak_dbtp", "rms_dbfs", "crest_db", "correlation"]
            if item[key] is not None and baseline[key] is not None
        }
    evidence = {
        "method": "Saved float32 output files, independently decoded by SoundFile. NumPy PCM sample peak/RMS/correlation; FFmpeg loudnorm input measurements of integrated loudness, loudness range and true peak. No DAW score reused.",
        "ffmpeg": subprocess.check_output([executable, "-version"], text=True).splitlines()[0],
        "limitations": "Measurements describe headroom, dynamics and stereo behavior; they do not decide subjective orchestral balance or artistic preference. True-peak/loudness results depend on FFmpeg's implementation. Float32 over-range samples expose possible PCM clipping without concealing them.",
        "renders": reports,
    }
    destination.write_text(json.dumps(evidence, indent=2, allow_nan=False), encoding="utf-8")
    print(destination.resolve())


if __name__ == "__main__":
    main()
