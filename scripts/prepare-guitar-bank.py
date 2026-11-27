"""Build the Noctave Guitar bank from the published Guitar-TECHS DI recordings."""

import hashlib
import io
import shutil
import struct
import urllib.request
import zipfile
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
CACHE = ROOT / "target" / "guitar-bank"
BANK = CACHE / "Electric Guitar.pcm"
SOURCE = "https://zenodo.org/records/14963133/files"
SHA256 = {
    "P1_singlenotes.zip": "130592ae5555476ea8e4070c0f3421794ef8b5e252dfa780745d07eedd0eb4a4",
    "P1_techniques.zip": "1e4b80a464182d345e129f3e1158b6c05690c60b5f9be4bde3fb26f23263236e",
    "P2_singlenotes.zip": "d6b54e40d22113d6c0a663165cb2af63735897a35bb45fc6d0ed49c944b548d9",
    "P2_techniques.zip": "05fc065c010add9e5348095d7198fdc45b967c657e3e12ef8afdb74808371816",
}
RATE = 48_000
OPEN = (40, 45, 50, 55, 59, 64)
FRETS = 23
HEADER = b"NCTGTR01"
VERSION = b"1\n"
STAMP = CACHE / "electric-guitar-bank-version.txt"


def archive(name):
    path = CACHE / name
    if not path.is_file():
        temporary = path.with_suffix(".download")
        try:
            with urllib.request.urlopen(f"{SOURCE}/{name}?download=1", timeout=120) as source:
                with temporary.open("wb") as dest:
                    shutil.copyfileobj(source, dest)
            with temporary.open("rb") as data:
                if hashlib.file_digest(data, "sha256").hexdigest() != SHA256[name]:
                    raise RuntimeError(f"Invalid SHA-256 for {name}")
            temporary.replace(path)
        finally:
            temporary.unlink(missing_ok=True)
    else:
        with path.open("rb") as data:
            if hashlib.file_digest(data, "sha256").hexdigest() != SHA256[name]:
                raise RuntimeError(f"Invalid SHA-256 for {path}")
    return path


def read_di(path, label):
    import numpy as np
    from scipy.io import wavfile
    from scipy.signal import butter, iirnotch, sosfilt

    with zipfile.ZipFile(path) as source:
        member = f"{path.stem}/audio/directinput/directinput_{label}.wav"
        rate, pcm = wavfile.read(io.BytesIO(source.read(member)))
    if rate != RATE or pcm.dtype.kind != "i":
        raise ValueError(f"Unexpected format for {member}")
    pcm = pcm if pcm.ndim == 1 else pcm[:, 0]
    signal = pcm.astype(np.float32) / np.float32(2 ** (8 * pcm.dtype.itemsize - 1))
    filters = [*butter(2, 35.0, "highpass", fs=RATE, output="sos")]
    if path.stem.startswith("P2"):
        for frequency in (60.0, 120.0, 180.0, 240.0, 300.0, 360.0, 540.0):
            b, a = iirnotch(frequency, 75.0, RATE)
            filters.append(np.concatenate((b, a)))
    return sosfilt(np.asarray(filters, dtype=np.float32), signal)


def cut(signal, start_seconds, muted):
    import numpy as np

    center = round(start_seconds * RATE)
    lo = max(0, center - round(0.070 * RATE))
    onset_search = signal[lo:center + round(0.38 * RATE)]
    grain = 144
    blocks = onset_search[:len(onset_search) // grain * grain].reshape(-1, grain)
    rms = np.sqrt(np.mean(blocks * blocks, axis=1))
    threshold = max(float(rms.max()) * 0.065, 0.00016)
    active = np.flatnonzero(rms > threshold)
    if not len(active):
        raise ValueError(f"No pick attack near {start_seconds:g} s")
    start = max(lo, lo + grain * (int(active[0]) - 1))
    frames = 43_200 if muted else 151_200
    audio = signal[start:start + frames].copy()
    attack = audio[:int(0.12 * RATE)]
    rms = float(np.sqrt(np.mean(attack * attack)))
    peak = float(np.max(np.abs(audio)))
    audio *= min((0.102 if muted else 0.090) / max(rms, 0.00016), 0.91 / max(peak, 0.00016), 250.0)
    audio[:36] *= np.linspace(0.0, 1.0, 36)
    fade = min(len(audio) // 4, 1_600 if muted else 3_000)
    audio[-fade:] *= np.linspace(1.0, 0.0, fade)
    return audio


def pitch_correction(audio, frequency, muted):
    import numpy as np

    segment = audio[250:8_000 if muted else 20_000]
    size = 65_536
    spectrum = np.abs(np.fft.rfft(segment * np.hanning(len(segment)), n=size))
    # The cleanest partial in a DI recording is sometimes above the fundamental.
    options = []
    for harmonic in range(1, 5):
        expected = size * frequency * harmonic / RATE
        lower = max(2, int(expected * 0.972))
        upper = min(len(spectrum) - 1, int(expected * 1.028) + 1)
        peak = lower + int(np.argmax(spectrum[lower:upper]))
        a, b, c = np.log(np.maximum(spectrum[peak - 1:peak + 2], 1e-12))
        delta = float(np.clip(0.5 * (a - c) / min(a - 2 * b + c, -1e-8), -0.5, 0.5))
        options.append((float(spectrum[peak]) / harmonic**0.45, expected / (peak + delta)))
    correction = max(options)[1]
    return float(np.clip(correction, 0.976, 1.025))


def pitched_samples(player, audio, muted):
    expected = 134 if player == 2 and muted else 138
    if len(audio) != expected * 4 * RATE:
        raise ValueError(f"Unexpected length from player {player}")
    slot = 0
    for string, root in enumerate(OPEN):
        first_fret = int(player == 2 and muted and 1 <= string <= 4)
        for fret in range(first_fret, FRETS):
            signal = cut(audio, slot * 4.0, muted)
            frequency = 440 * 2 ** ((root + fret - 69) / 12)
            yield (player - 1, int(muted), string, fret), signal, pitch_correction(signal, frequency, muted)
            slot += 1


def harmonic_samples(player, audio):
    # P1 performed four nodes per string. P2 recorded five and there is a one-second lead-in.
    slots, lead_in, octave = (4, 0, 3) if player == 1 else (5, 1, 2)
    if len(audio) != (lead_in + slots * len(OPEN) * 4) * RATE:
        raise ValueError(f"Unexpected harmonics length from player {player}")
    for string, root in enumerate(OPEN):
        fundamental = 440 * 2 ** ((root - 69) / 12)
        for mode, partial, position in [(2, 4, 0), (3, 3, 1), (4, 2, octave)]:
            signal = cut(audio, lead_in + (string * slots + position) * 4.0, False)
            yield (player - 1, mode, string, 0), signal, pitch_correction(signal, fundamental * partial, False)


def build():
    import numpy as np

    entries = []
    offset = 0
    temporary = BANK.with_suffix(".partial")
    count = 2 * (2 * len(OPEN) * FRETS + 3 * len(OPEN)) - 4
    with temporary.open("wb") as output:
        output.write(HEADER + struct.pack("<II", RATE, count))
        output.write(bytes(16 * count))
        for player in (1, 2):
            notes = archive(f"P{player}_singlenotes.zip")
            techniques = archive(f"P{player}_techniques.zip")
            for path, label, sampler in (
                (notes, "allsinglenotes", lambda source: pitched_samples(player, source, False)),
                (techniques, "PalmMute", lambda source: pitched_samples(player, source, True)),
                (techniques, "Harmonics", lambda source: harmonic_samples(player, source)),
            ):
                for (guitar, mode, string, fret), audio, tune in sampler(read_di(path, label)):
                    entries.append(struct.pack("<BBBBIIf", guitar, mode, string, fret, offset, len(audio), tune))
                    output.write(np.round(audio * 32767.0).astype("<i2").tobytes())
                    offset += len(audio)
        if len(entries) != count:
            raise ValueError(f"Expected {count} samples, found {len(entries)}")
        output.seek(16)
        output.write(b"".join(entries))
    temporary.replace(BANK)
    STAMP.write_bytes(VERSION)


if __name__ == "__main__":
    CACHE.mkdir(parents=True, exist_ok=True)
    if not BANK.is_file() or not STAMP.is_file() or STAMP.read_bytes() != VERSION:
        build()
    print(BANK)
