"""Compare Forge audit renders. Requires NumPy. Input is interleaved stereo f32 LE."""
import argparse
import csv
from pathlib import Path
import numpy as np


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("render", type=Path)
    parser.add_argument("report", type=Path)
    args = parser.parse_args()
    bank = Path(__file__).resolve().parents[1] / "plugins/noctave-forge/src/programs.txt"
    rigs = []
    for line in bank.read_text(encoding="utf8").splitlines():
        genre, *names = line.split("|")
        rigs.extend((genre, n) for n in names)
    if len(rigs) != 480 or len(set(rigs)) != 480:
        raise ValueError("Unexpected preset count or repeated names")
    audio = np.memmap(args.render, "<f4", "r").reshape(len(rigs), -1, 2)
    if audio.shape[1] < 4800:
        raise ValueError("Use a fixture of at least 100 ms")
    # Sampled, aligned mono waveforms flag potential near copies. This metric
    # is invariant to simple gain changes but sensitive to phase and delay.
    matrix = np.stack([frames[::10].mean(1) for frames in audio])
    norm = np.linalg.norm(matrix, axis=1)
    if not np.isfinite(norm).all() or norm.min() <= 1e-6:
        raise ValueError("Invalid or silent mono fold")
    matrix /= norm[:, None]
    correlations = np.abs(matrix @ matrix.T)
    np.fill_diagonal(correlations, 0.)
    closest = correlations.argmax(1)
    rows = []
    for i, ((genre, name), frames) in enumerate(zip(rigs, audio)):
        peak = np.max(np.abs(frames))
        if not (0.00001 < peak < 1.):
            raise ValueError(f"Invalid level in {name}")
        rms = 10 * np.log10(np.mean(frames ** 2))
        j = closest[i]
        rows.append([i + 1, genre, name, round(float(rms), 2),
                     round(float(20*np.log10(peak)), 2), rigs[j][1],
                     round(float(correlations[i, j]), 6)])
    with args.report.open("w", newline="", encoding="utf-8-sig") as f:
        writer = csv.writer(f)
        writer.writerow(["ID", "Style", "Preset", "RMS dBFS", "Peak dBFS",
                         "Closest preset", "Absolute correlation"])
        writer.writerows(rows)
    levels = np.asarray([r[3] for r in rows])
    print(f"{len(rows)} presets. Median RMS {np.median(levels):.2f} dBFS, range {levels.min():.2f} to {levels.max():.2f}")
    print("Highest peak dBFS", max(r[4] for r in rows))
    for threshold in (0.99, 0.995, 0.999):
        print("Pairs above", threshold, np.count_nonzero(correlations > threshold) // 2)
    print("Closest pair", max(rows, key=lambda x: x[-1]))
    if correlations.max() > 0.99999:
        raise ValueError("Check potential duplicate or polarity-inverted rigs")


if __name__ == "__main__":
    main()
