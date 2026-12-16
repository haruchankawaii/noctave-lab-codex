"""Rebuild Forge's original DI phrases from the licensed Noctave Guitar sample bank.

Requires NumPy. No amp, gain stage, or effects processing is printed.
See plugins/noctave-forge/IR-SOURCES.md for the recording credits and licences.
"""
from pathlib import Path
import struct
import argparse
import numpy as np


RATE = 48000
ROOT = Path(__file__).resolve().parents[1]
DEFAULT = ROOT / "output/Noctave-Studio/Plugins/Noctave Guitar.vst3/Contents/Resources/Electric Guitar.pcm"


def bank(path):
    with path.open("rb") as f:
        tag, rate, count = struct.unpack("<8sII", f.read(16))
        if tag != b"NCTGTR02" or rate != RATE or not 584 <= count <= 1136:
            raise ValueError("Need a version 2 Noctave Guitar bank")
        pcm = np.memmap(path, "<i2", "r", offset=16 + count * 24)
        sounds = {}
        for _ in range(count):
            pick, art, string, fret, at, n, tune, _, _ = struct.unpack("<4BIIfII", f.read(24))
            sounds[pick, art, string, fret] = pcm[at:at+n], tune
    return sounds


class Phrase:
    def __init__(self, sounds, tempo):
        self.sounds = sounds
        self.beat = RATE * 60 / tempo
        self.x = np.zeros(round(8.25 * self.beat))

    def note(self, t, dur, string, fret, level, art=0, pickup=0, cents=0):
        start = round(self.beat * t)
        wave, speed = self.sounds[pickup, art, string, fret]
        speed *= 2 ** (cents / 1200)
        n = min(round(self.beat * dur), int(len(wave) / speed), len(self.x) - start)
        v = np.interp(np.arange(n) * speed, np.arange(len(wave)), wave)
        fade = min(n // 2, 550 if art == 1 else 1800)
        v[-fade:] *= np.cos(np.linspace(0, np.pi / 2, fade)) ** 2
        self.x[start:start+n] += v * level

    def chord(self, at, frets, dur, velocity, up=False):
        notes = [(j, fret) for j, fret in enumerate(frets) if fret >= 0]
        if up:
            notes.reverse()
        for k, (string, fret) in enumerate(notes):
            delay = k * (0.011 if up else 0.015)
            self.note(at + delay, dur - delay, string, fret,
                      velocity * (1.0 - k * 0.042), cents=[-1.5, 0, 1.1, -0.6, 0.8, 1.2][string])

    def save(self, name):
        x = self.x
        x[:36] *= np.linspace(0, 1, 36)
        x[-2400:] *= np.linspace(1, 0, 2400)
        x *= 0.25 / np.abs(x).max()
        pcm = np.rint(x * 32767).astype("<i2")
        pcm.tofile(ROOT / "plugins/noctave-forge/library" / (name + ".pcm"))
        print(f"{name} {len(x)/RATE:.2f}s · RMS {10*np.log10(np.mean(x*x)):.1f} dBFS")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("bank", nargs="?", type=Path, default=DEFAULT)
    sounds = bank(parser.parse_args().bank)
    # Syncopated low E pedal with a b2 and a tritone, then open fifths.
    chug = Phrase(sounds, 126)
    for i, (at, fret, dur, level) in enumerate([
            (0, 0, .38, 1.), (.51, 0, .18, .77), (.754, 0, .18, .83),
            (1.24, 1, .34, .95), (1.993, 0, .21, .94), (2.26, 0, .16, .72),
            (2.50, 6, .41, .93), (3.26, 0, .19, .8), (3.51, 0, .23, .87),
            (4.0, 0, .39, .97), (4.49, 0, .21, .8), (5.01, 1, .36, 1.),
            (6.49, 0, .19, .81), (6.75, 0, .20, .87)]):
        chug.note(at, dur, 0, fret, level, art=1, pickup=i % 2, cents=(i % 3 - 1) * 2)
    chug.chord(5.5, [3, 5, 5], .82, .59)
    chug.chord(7., [0, 2, 2], 1.2, .66)
    chug.save("palm")
    # Add9 voicings with alternating downstrokes and upper-string answers.
    chords = Phrase(sounds, 108)
    for j, frets in enumerate([[0, 2, 4, 0, 0, 0], [-1, 3, 2, 0, 3, 0],
                              [3, 2, 0, 0, 3, 3], [-1, -1, 0, 2, 3, 0]]):
        chords.chord(2*j, frets, 1.38 if j < 3 else 2.13, .72)
        if j < 3:
            chords.chord(2*j + 1.49, [-1] * 3 + frets[3:], .45, .44, up=True)
    chords.save("strum")
    # Harmonic cascade recorded on the open strings. Overlap the tails.
    bells = Phrase(sounds, 104)
    for i, (t, string, art) in enumerate([
            (0, 0, 4), (.49, 1, 4), (1., 2, 4), (1.5, 3, 4), (2., 4, 4),
            (2.75, 5, 4), (3.51, 4, 4), (4., 0, 3), (4.5, 1, 3),
            (5., 2, 3), (5.75, 3, 3), (6., 4, 3), (7., 5, 4)]):
        bells.note(t, 1.99, string, 0, .92 if i % 2 == 0 else .71, art, i % 2)
    bells.save("bells")


if __name__ == "__main__":
    main()
