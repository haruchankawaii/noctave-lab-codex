"""Compare equal-setting isolated v1/v2 drum renders and acoustic references.

Measurements describe spectral/envelope changes, not acoustic realism scores.
The script performs no downloads and imports its measurement helper safely.
"""
from pathlib import Path
import argparse
import hashlib
import json

import numpy as np
from scipy.io import wavfile
from scipy.signal import resample_poly

from drum_reference_analysis import BANDS, decode_audio, align_mono, measure_pcm

PIECES = ["Kick", "Snare", "Rim", "LowTom", "MidTom", "HighTom", "ClosedHat", "PedalHat", "OpenHat", "Crash", "Ride", "RideBell"]
LEVELS = ["soft", "medium", "hard"]


def find_render(directory, index, layer):
    path = directory / f"piece-{index:02}-velocity-{layer}.wav"
    if not path.exists():
        raise FileNotFoundError(f"Missing isolated render: {path}")
    return path


def audition_segment(pcm, rate):
    mono, _ = align_mono(pcm, rate)
    divisor = int(np.gcd(rate, 48000))
    mono = resample_poly(mono, 48000 // divisor, rate // divisor)
    rms_window = mono[:min(len(mono), 72000)]
    mono = mono * (.06 / max(float(np.sqrt(np.mean(rms_window ** 2))), 1e-30))
    segment = np.zeros(144000)
    segment[:min(len(mono), len(segment))] = mono[:len(segment)]
    return segment


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--v1", required=True, type=Path, help="Directory of original-engine isolated dry renders")
    parser.add_argument("--v2", required=True, type=Path, help="Directory of revised-engine isolated dry renders")
    parser.add_argument("--references", required=True, type=Path, help="manifest-and-metrics.json from reference analyzer")
    parser.add_argument("--output", required=True, type=Path, help="JSON report path")
    parser.add_argument("--audition", type=Path, help="Optional 48k float32 mono WAV, hard hits v1 then v2, 3s each")
    args = parser.parse_args()
    # Validate every output before reading any audio or creating directories.
    # Resolve symlinks as well as relative paths to preserve original inputs.
    source_paths = {args.references.resolve()}
    source_paths.update(
        (directory / f"piece-{index:02}-velocity-{layer}.wav").resolve()
        for directory in [args.v1, args.v2]
        for index in range(len(PIECES)) for layer in range(1, 4)
    )
    outputs = [("--output", args.output)]
    if args.audition:
        outputs.append(("--audition", args.audition))
    for option, path in outputs:
        if path.resolve() in source_paths:
            parser.error(f"{option} must not overwrite an input WAV or reference manifest: {path}")
    if args.audition and args.output.resolve() == args.audition.resolve():
        parser.error("--output and --audition must name different files")
    reference_manifest = json.loads(args.references.read_text(encoding="utf-8"))
    comparisons = []
    audition = []
    for index, piece in enumerate(PIECES):
        for layer, level in enumerate(LEVELS, 1):
            versions = {}
            audio = {}
            for name, directory in [("v1", args.v1), ("v2", args.v2)]:
                path = find_render(directory, index, layer)
                pcm, rate = decode_audio(path)
                audio[name] = (pcm, rate)
                versions[name] = {
                    "path": str(path.resolve()), "sha256": hashlib.sha256(path.read_bytes()).hexdigest(),
                    "metrics": measure_pcm(pcm, rate, normalize_rms=True),
                }
            reference_piece = "SnareClose" if piece == "Snare" else piece
            refs = [
                item for item in reference_manifest["files"]
                if item["piece"] == reference_piece and item["level"] == level
            ]
            # Different kit sizes have no mid-tom/rim reference in this subset.
            reference = refs[0] if refs else None
            deltas = {}
            for stage in ["attack", "body", "tail"]:
                before = versions["v1"]["metrics"]["stages"][stage]
                after = versions["v2"]["metrics"]["stages"][stage]
                if before and after:
                    deltas[stage] = {
                        "power_centroid_change_hz": after["power_centroid_hz"] - before["power_centroid_hz"],
                        "band_energy_change_percentage_points": [100 * (b - a) for a, b in zip(before["bands_energy"], after["bands_energy"])],
                    }
            comparisons.append({
                "piece": piece, "level": level, "render_velocity": [.25, .55, .9][layer - 1],
                **versions, "reference": reference, "v2_minus_v1": deltas,
            })
            if level == "hard":
                print(piece, "body centroid Hz v1/v2/ref", *(round(versions[name]["metrics"]["stages"]["body"]["power_centroid_hz"]) for name in ["v1", "v2"]), round(reference["metrics"]["stages"]["body"]["power_centroid_hz"]) if reference else "none", flush=True)
                if args.audition:
                    pair = [audition_segment(*audio[name]) for name in ["v1", "v2"]]
                    # A common attenuation for each pair prevents peak clipping
                    # while retaining the equal RMS of its two source hits.
                    attenuation = min(1., .85 / max(np.max(abs(part)) for part in pair))
                    audition.extend(part * attenuation for part in pair)
    report = {
        "method": "Isolated identical dry settings and source MIDI velocities; equal onset detection and attack/body/tail windows; mono/DC centered; source RMS normalized over first 1.5s for analysis. Band fractions and relative envelopes are inherently gain-invariant.",
        "limitations": "These are engineering measurements, not a realism score. Single jazz reference kit/mic/velocity layers differ from genre settings. No recorded reference PCM enters runtime. Comparison requires original and revised isolated outputs with equal project settings; stitched demonstrations contaminate cymbal tails and are deliberately unsupported.",
        "band_edges_hz": BANDS,
        "reference_manifest": str(args.references.resolve()), "comparisons": comparisons,
    }
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, indent=2, allow_nan=False), encoding="utf-8")
    if args.audition:
        args.audition.parent.mkdir(parents=True, exist_ok=True)
        wavfile.write(args.audition, 48000, np.concatenate(audition).astype(np.float32))
        print("A/B hard hits:", args.audition.resolve(), "piece order", ", ".join(PIECES), "v1 3s then v2 3s", flush=True)
    print("Report:", args.output.resolve(), flush=True)


if __name__ == "__main__":
    main()
