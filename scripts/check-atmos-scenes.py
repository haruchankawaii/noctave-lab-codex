"""Compare equal MIDI performances from the Atmos render_bank test."""
from pathlib import Path
import re
import sys

import numpy as np


def main(path):
    scenes = Path(__file__).resolve().parents[1] / "plugins/noctave-atmos/src/scenes.rs"
    names = re.findall(r'name:\s*"([^"]+)"', scenes.read_text())
    audio = np.fromfile(path, "<f4").reshape(len(names), 72000)
    if not np.isfinite(audio).all() or np.max(abs(audio)) >= 1:
        raise ValueError("Invalid samples")
    rms = 10 * np.log10(np.mean(audio**2, axis=1))
    print("RMS dBFS min, median, max", np.percentile(rms, [0, 50, 100]))

    # Six successive half-second windows with 30 Hz bands. Compare the
    # evolution of spectral energy independent of the global output gain.
    frames = audio.reshape(len(names), 30, 2400) * np.hanning(2400)
    spectrum = abs(np.fft.rfft(frames))[:, :, :1200]
    bands = spectrum.reshape(len(names), 6, 5, 400, 3)
    vectors = np.mean(bands**2, axis=(2, 4)).reshape(len(names), -1) ** 0.25
    vectors /= np.linalg.norm(vectors, axis=1)[:, None]
    similarity = np.triu(vectors @ vectors.T, k=1)
    print("Pairs above 0.95", int(np.sum(similarity > 0.95)))
    # This is a review aid. It cannot determine perceived musical similarity.
    for pair in similarity.ravel().argsort()[:-11:-1]:
        i, j = np.unravel_index(pair, similarity.shape)
        print(f"{similarity[i, j]:.4f}  {names[i]} / {names[j]}")


if __name__ == "__main__":
    main(sys.argv[1])
