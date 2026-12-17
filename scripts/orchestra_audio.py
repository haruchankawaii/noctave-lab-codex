"""Offline preparation for the Gallery portion of Noctave Orchestra.

A zone is one real performance. Retain stereo, velocity layers, bow changes
and repeated plucks. Never overwrite the upstream recording.
"""
from concurrent.futures import ThreadPoolExecutor
import json
import math
from pathlib import Path
import struct

import numpy as np
from scipy import signal
import soundfile as sf

RATE = 44100
FADE = 2048  # must match sample_pool.rs
SUSTAINED = {11, 12, 13, 14, 15}


def tuning(wave, root, sound):
    # Measure stable harmonics, not just the loudest bin. The fundamental can
    # be quieter than the third partial on a bowed string or pipe organ.
    freq = 440 * 2 ** ((root - 69) / 12)
    n = 1 << 17
    excerpt = wave[:RATE * 2]
    power = np.sum(np.abs(np.fft.rfft(excerpt * np.hanning(len(excerpt))[:, None],
                                     n=n, axis=0)), axis=1)
    estimates = []
    for harmonic in range(1, 8 if sound in SUSTAINED or sound == 16 else 4):
        if freq * harmonic > 15500:
            break
        center = freq * harmonic * n / RATE
        lo, hi = math.floor(center * .972), math.ceil(center * 1.029)
        peak = lo + np.argmax(power[lo:hi + 1])
        if peak in (lo, hi) or power[peak] < .028 * np.max(power):
            continue
        a, b, c = np.log(1e-12 + power[peak - 1:peak + 2])
        delta = np.clip(.5 * (a - c) / min(-1e-10, a - 2 * b + c), -.5, .5)
        cents = 1200 * math.log2((peak + delta) / center)
        if abs(cents) <= 45:
            estimates.append((cents, power[peak] / math.sqrt(harmonic)))
    if not estimates:
        return 1., None
    total = sum(w for _, w in estimates)
    weight = 0
    for cents, w in sorted(estimates):
        weight += w
        if weight >= total * .5:
            break
    # Preserve the characteristic beating of an organ's multiple ranks and
    # natural inharmonic bell overtones. Correct clear drift without flattening
    # the small differences between consecutive performances.
    if sound in {6, 11, 12, 13, 14}:
        return 1., round(cents, 2)
    correction = math.copysign(max(0., abs(cents) - 2.), cents)
    return 2 ** (-correction / 1200), round(cents, 2)


def sustain(wave):
    # Search over the steady bow / pipe tone, maximizing correlation across both
    # channels, with a penalty for different amplitude at either end. Playback
    # crossfades the two matching windows ending at start and end, respectively.
    left = min(int(len(wave) * .67), RATE * 4)
    right = min(int(len(wave) * .84), RATE * 6)
    window = wave[left - FADE:right]
    powers = np.r_[0., np.cumsum(np.square(window).sum(axis=1), dtype=np.float64)]
    energies = powers[FADE:] - powers[:-FADE]
    best = (-1., 0, 0)
    for fraction in [.21, .265, .315, .38, .44, .50]:
        start = int(min(len(wave), RATE * 6) * fraction)
        ref = wave[start - FADE:start]
        dots = sum(signal.correlate(channel, reference, mode="valid", method="fft")
                   for channel, reference in zip(window.T, ref.T))
        scores = 2 * dots / (energies + np.square(ref).sum() + 1e-12)
        pos = int(np.argmax(scores))
        best = max(best, (float(scores[pos]), start, left + pos))
    if best[0] < .38:
        raise ValueError(f"No stable sustain found ({best[0]:.3f})")
    return best


def prepare(item):
    row, path = item
    sound, root, velocity = (row[k] for k in ("sound", "root", "velocity"))
    wave, sr = sf.read(path, always_2d=True, dtype="float64")
    if not np.isfinite(wave).all() or wave.shape[1] not in (1, 2):
        raise ValueError(row["path"])
    if sr != RATE:
        wave = signal.resample_poly(wave, RATE // math.gcd(sr, RATE),
                                   sr // math.gcd(sr, RATE), axis=0)
    # Remove microphone rumble below musical content. Cap well below the
    # fundamental so even A0 retains its body.
    cutoff = min(105., 440 * 2 ** ((root - 69) / 12) * .38)
    wave = signal.sosfilt(signal.butter(3, cutoff, "highpass", fs=RATE, output="sos"),
                          wave, axis=0)
    peak = np.max(np.abs(wave))
    if peak < 1e-5:
        raise ValueError(f"Silent recording: {row['path']}")
    onset = np.flatnonzero(np.max(np.abs(wave), axis=1) > peak * .026)[0]
    wave = wave[max(0, onset - 320):][:RATE * 16].copy()
    tune, cents = tuning(wave, root, sound)
    # Two manually checked outliers lie beyond the automatic +/-45 cent
    # search. Their fundamental/partials measure -87 and +47 cents.
    if "measured_cents" in row:
        cents = row["measured_cents"]
        tune = 2 ** (-cents / 1200)
    if cents is None:
        raise ValueError(f"Review unconfirmed pitch: {row['path']}")
    start = end = 0
    score = None
    if sound in SUSTAINED:
        score, start, end = sustain(wave)
        wave = wave[:end + 256]
    else:
        # Trailing room tone below -52 dB relative to the attack need not occupy
        # voices. Keep the natural decay and feather the final 180 ms.
        frame = 1102
        blocks = wave[:len(wave) // frame * frame].reshape(-1, frame, wave.shape[1])
        active = np.flatnonzero(np.max(np.abs(blocks), axis=(1, 2)) > peak * .0025)
        if len(active):
            wave = wave[:max(RATE, (active[-1] + 10) * frame)]
        tail = min(len(wave) // 4, int(.18 * RATE))
        wave[-tail:] *= np.cos(np.linspace(0., np.pi / 2, tail))[:, None] ** 2
    wave[:24] *= np.linspace(0., 1., 24)[:, None]
    # Calibrate local loudness within a dynamic layer. Playback provides the
    # continuous velocity curve. A peak ceiling protects the transient itself.
    blocks = wave[:len(wave) // 2205 * 2205].reshape(-1, 2205, wave.shape[1])
    level = np.sqrt(np.max(np.mean(np.square(blocks), axis=(1, 2))))
    gain = min(.87 / peak, .137 / level) * 2 ** (-max(0., root - 77) / 58)
    wave *= gain
    rng = np.random.default_rng(int(row["git"][:8], 16))
    pcm = np.rint(wave * 32767 + rng.random(wave.shape) - rng.random(wave.shape))
    if np.max(np.abs(pcm)) > 32767:
        raise ValueError(row["path"])
    info = dict(name=Path(row["path"]).stem, sound=sound, key=root, velocity=velocity,
                frames=len(wave), cents=cents, tune=tune, correlation=score,
                peak=float(np.max(np.abs(wave))), rms=float(level * gain))
    return info, (sound, root, velocity, wave.shape[1] - 1, len(wave), tune, start, end), pcm.astype("<i2").tobytes()


def build(items, destination):
    partial = destination.with_suffix(".partial")
    count = len(items)
    report = []
    index = bytearray(struct.pack("<8sII", b"NCGAL001", RATE, count))
    with ThreadPoolExecutor(max_workers=4) as pool, partial.open("wb") as stream:
        stream.seek(16 + 24 * count)
        offset = 0
        # Bound outstanding PCM work even when the first take is slow.
        def prepared():
            for start in range(0, len(items), 16):
                yield from pool.map(prepare, items[start:start + 16])

        for i, (info, record, payload) in enumerate(prepared(), 1):
            report.append(info)
            index.extend(struct.pack("<BBBBIIfII", *record[:4], offset, *record[4:]))
            stream.write(payload)
            offset += len(payload)
            if i % 100 == 0 or i == count:
                print("Prepared", i, "of", count, flush=True)
        stream.seek(0)
        stream.write(index)
    partial.replace(destination)
    destination.with_suffix(".json").write_text(json.dumps(report, indent=1), encoding="utf8")
