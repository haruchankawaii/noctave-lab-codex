"""Pack the cleared DI recordings and isolated slap/pop attacks into the VST3 bank."""

from collections import Counter, defaultdict
import hashlib
from pathlib import Path
import re
import runpy
import shutil
import struct
import subprocess
import urllib.request
import wave

import numpy as np
from scipy.signal import butter, correlate, resample_poly, sosfilt


ROOT = Path(__file__).resolve().parents[1]
CACHE = ROOT / "target" / "bass-bank"
BANK = CACHE / "Electric Bass.pcm"
STAMP = CACHE / "electric-bass-bank-version.txt"
VERSION = b"1\n"
HEADER = b"NCTBAS01"
RECORD = struct.Struct("<BBBBIIfIIf")
RATE = 48_000
FADE = 1536
FREQUENCIES = {"c": 0, "db": 1, "d": 2, "eb": 3, "e": 4, "f": 5, "gb": 6, "g": 7, "ab": 8, "a": 9, "bb": 10, "b": 11}
VELOCITIES = {"p": 26, "mp": 51, "mf": 80, "f": 111, "ff": 115}
GROUPS = (
    ("darkblack/reg", 0, 1.83, 0.098),
    ("babyblue/reg", 1, 1.83, 0.104),
    ("darkblack/stac", 4, 0.53, 0.104),
    ("darkblack/ghost", 5, 0.31, 0.071),
    ("darkblack/rel", 6, 0.23, 0.085),
)
SOURCES = {
    "funky": (
        "https://upload.wikimedia.org/wikipedia/commons/b/b0/Funky_Slap_Bass_line.ogg",
        "dd169628ce6334fadde31c13712810fbcc0f90197488d1a1646f909e20207b79",
    ),
    "minor": (
        "https://upload.wikimedia.org/wikipedia/commons/e/ee/Slap_Bass_line_over_an_Am_chord_progression.ogg",
        "922e9dca51fdae7a1a0fa904e025ebba29314d0746fce07ba631e00a29a7045f",
    ),
    "six": (
        "https://upload.wikimedia.org/wikipedia/commons/2/2d/Slap_bass_on_a_6_string.ogv?download=1",
        "2bf653c543ca71a2833403fb519409cf8eba810ac88342c8ccb3a51809b3ec79",
    ),
}
# Selected attacks with a clear pitched segment. Each stop lies before the
# next change of note. The rendered bank contains isolated attacks only.
# Source, style (2 thumb, 3 pop), MIDI pitch, velocity, attack time, cut length.
TAKES = (
    ("funky", 2, 30, 54, 1.7875, .104),
    ("funky", 2, 31, 110, 1.9425, .109),
    ("funky", 2, 31, 110, 6.8950, .112),
    ("funky", 2, 33, 54, 2.8475, .123),
    ("funky", 2, 33, 54, 2.9950, .122),
    ("funky", 2, 33, 110, 5.8475, .120),
    ("minor", 2, 33, 110, 1.4475, .119),
    ("minor", 2, 35, 54, 2.9600, .122),
    ("minor", 2, 35, 110, 4.4700, .105),
    ("funky", 2, 36, 54, 2.2350, .113),
    ("funky", 2, 36, 54, 16.6400, .121),
    ("funky", 2, 38, 54, 22.0475, .117),
    ("funky", 2, 38, 54, 22.2100, .114),
    ("funky", 2, 38, 110, 22.6275, .121),
    ("minor", 2, 38, 110, 6.8675, .124),
    ("minor", 2, 40, 54, 5.9625, .113),
    ("minor", 2, 40, 110, 8.0550, .123),
    ("minor", 2, 40, 110, 11.2050, .110),
    ("six", 2, 43, 110, .3475, .100),
    ("six", 2, 43, 110, .4675, .098),
    ("funky", 3, 43, 56, 2.0800, .109),
    ("funky", 3, 43, 56, 7.0425, .113),
    ("minor", 3, 43, 114, .8700, .111),
    ("minor", 3, 43, 114, 2.0550, .120),
    ("funky", 3, 45, 56, 4.4875, .123),
    ("funky", 3, 45, 56, 23.2500, .116),
    ("six", 3, 45, 114, 4.0800, .086),
    ("funky", 3, 48, 56, 4.2050, .112),
    ("funky", 3, 48, 56, 23.3900, .121),
    ("six", 3, 48, 114, 2.3875, .111),
    ("six", 3, 50, 114, 1.0175, .114),
    ("six", 3, 50, 114, 2.9975, .090),
    ("funky", 3, 52, 56, 19.9575, .122),
    ("six", 3, 52, 114, 3.7025, .110),
    ("funky", 3, 55, 114, 13.9400, .118),
    ("funky", 3, 55, 114, 16.3375, .117),
    ("minor", 3, 57, 56, 9.2600, .123),
    ("six", 3, 57, 114, 2.6500, .111),
    ("six", 3, 57, 114, 4.8375, .092),
)


def hz(key):
    return 440.0 * 2 ** ((key - 69) / 12)


def read_di(path):
    with wave.open(str(path), "rb") as audio:
        if (audio.getframerate(), audio.getnchannels(), audio.getsampwidth()) != (44_100, 1, 3):
            raise ValueError(f"Unexpected DI format in {path.name}")
        pcm = np.frombuffer(audio.readframes(audio.getnframes()), dtype=np.uint8)
    # Some releases have an extra RIFF padding byte at the end of data.
    words = pcm[:len(pcm) // 3 * 3].reshape(-1, 3)
    samples = np.zeros((len(words), 4), dtype=np.uint8)
    samples[:, 1:] = words
    signal = samples.view("<i4").ravel().astype(np.float32) / np.float32(2**31)
    signal = resample_poly(signal, 160, 147)
    return sosfilt(butter(2, 13.0, "highpass", fs=RATE, output="sos").astype(np.float32), signal)


def cut(signal, seconds, level):
    grain = 96
    search_frames = min(len(signal), 19_200) // grain * grain
    if search_frames < grain:
        raise ValueError("DI recording is shorter than 2 ms")
    search = signal[:search_frames].reshape(-1, grain)
    peaks = np.sqrt(np.mean(search * search, axis=1))
    threshold = max(0.00009, float(peaks.max()) * 0.036)
    active = np.flatnonzero(peaks > threshold)
    if not len(active):
        raise ValueError("Empty DI performance")
    start = max(0, (int(active[0]) - 1) * grain)
    result = signal[start:start + round(seconds * RATE)].copy()
    rms = np.sqrt(np.mean(result[144:5904] ** 2))
    peak = np.max(np.abs(result))
    result *= min(level / max(float(rms), 0.0001), 0.93 / max(float(peak), 0.0001), 16.0)
    result[:28] *= np.linspace(0.0, 1.0, 28)
    fade = min(3000, len(result) // 4)
    result[-fade:] *= np.linspace(1.0, 0.0, fade)
    return result


def pitch_correction(signal, frequency):
    body = signal[800:min(22_000, len(signal))]
    size = 131_072
    spectrum = np.abs(np.fft.rfft(body * np.hanning(len(body)), n=size))
    candidates = []
    for harmonic in range(1, 8):
        center = size * frequency * harmonic / RATE
        low = max(2, round(center * 0.969))
        high = max(low + 1, round(center * 1.031))
        peak = low + int(np.argmax(spectrum[low:high + 1]))
        left, middle, right = np.log(np.maximum(spectrum[peak - 1:peak + 2], 1e-10))
        correction = np.clip(0.5 * (left - right) / min(left - 2 * middle + right, -1e-8), -0.5, 0.5)
        candidates.append((float(spectrum[peak]) / harmonic**0.45, center / (peak + correction)))
    return float(np.clip(max(candidates)[1], 0.965, 1.035))


def loop_points(signal, frequency, tune, start_seconds, end_seconds):
    start = round(start_seconds * RATE)
    period = RATE * tune / frequency
    expected = start + round(round((end_seconds * RATE - start) / period) * period)
    margin = round(period * 0.55)
    if expected + margin >= len(signal) - 3000:
        return 0, 0, 1.0
    before = signal[start - FADE:start]
    search = signal[expected - margin - FADE:expected + margin]
    end = expected - margin + int(np.argmax(correlate(search, before, mode="valid")))
    after = signal[end - FADE:end]
    if float(np.sqrt(np.mean(after ** 2))) < 0.0007:
        return 0, 0, 1.0
    gain = float(np.linalg.norm(after) / max(float(np.linalg.norm(before)), 0.0001))
    return start, end, float(np.clip(gain, 0.20, 0.985))


def karoryfer_samples(source):
    for folder, style, seconds, level in GROUPS:
        for path in sorted((source / "Samples" / folder).glob("*.wav")):
            note, octave = re.search(r"_([a-g]b?)(\d)_", path.stem).groups()
            # The filenames label the octave above the recorded fundamentals.
            # For example, the file labeled b1 contains the low B0 (MIDI 23).
            key = int(octave) * 12 + FREQUENCIES[note]
            fields = path.stem.split("_")
            velocity = VELOCITIES.get(fields[-2], 80)
            if style == 5:
                velocity = 40 if fields[-2] == "p" else 110
            take = int(fields[-1][2:])
            try:
                audio = cut(read_di(path), seconds, level)
            except (ValueError, wave.Error) as error:
                raise ValueError(f"Unusable DI take {path.name}") from error
            tune = pitch_correction(audio, hz(key)) if style in (0, 1, 4) else 1.0
            loop = loop_points(audio, hz(key), tune, 0.79, 1.42) if style < 2 else (0, 0, 1.0)
            yield (style, key, velocity, take), audio, tune, loop


def preview_source(name):
    url, checksum = SOURCES[name]
    folder = CACHE / "slap"
    folder.mkdir(parents=True, exist_ok=True)
    path = folder / (name + Path(url.split("?")[0]).suffix)
    if not path.is_file():
        temp = path.with_suffix(".partial")
        try:
            request = urllib.request.Request(url, headers={"User-Agent": "NoctaveLab-Assets/1"})
            with urllib.request.urlopen(request, timeout=75) as response, temp.open("wb") as output:
                shutil.copyfileobj(response, output)
            if file_digest(temp) != checksum:
                raise ValueError(f"Slap recording changed: {name}")
            temp.replace(path)
        finally:
            temp.unlink(missing_ok=True)
    if file_digest(path) != checksum:
        raise ValueError(f"Slap recording changed: {name}")
    command = ["ffmpeg", "-nostdin", "-hide_banner", "-loglevel", "error", "-i", str(path),
               "-vn", "-ac", "1", "-ar", str(RATE), "-f", "f32le", "pipe:1"]
    pcm = subprocess.run(command, capture_output=True, check=True).stdout
    audio = np.frombuffer(pcm, dtype="<f4")
    return sosfilt(butter(2, 22.0, "highpass", fs=RATE, output="sos"), audio)


def file_digest(path):
    with path.open("rb") as data:
        return hashlib.file_digest(data, "sha256").hexdigest()


def join_attack(attack, body, body_pitch, body_tune, root, attack_tune, level):
    overlap = 1024
    signal = attack.astype(np.float32, copy=True)
    signal *= min(level / max(float(np.sqrt(np.mean(signal ** 2))), 0.0001), 0.83 / max(float(np.max(np.abs(signal))), 0.0001))
    signal[:55] *= np.linspace(0, 1, 55)
    previous = signal[-overlap:]
    ratio = body_tune / attack_tune * 2 ** ((root - body_pitch) / 12)
    margin = round(RATE / hz(root))
    frames = round(RATE * 1.43) - len(signal) + overlap
    indices = round(RATE * 0.145) + np.arange(-margin, frames + margin) * ratio
    tail = np.interp(indices, np.arange(len(body)), body)
    match = int(np.argmax(correlate(tail[:2 * margin + overlap], previous, mode="valid")))
    tail = tail[match:match + frames].astype(np.float32)
    relative = np.linalg.norm(previous) / max(float(np.linalg.norm(tail[:overlap])), 0.0001)
    tail *= np.clip(relative, 0.7, 1.7)
    fade = np.linspace(0.0, 1.0, overlap)
    tail[:overlap] = previous * (1.0 - fade) + tail[:overlap] * fade
    tail[-3000:] *= np.linspace(1.0, 0.0, 3000)
    return np.clip(np.concatenate((signal[:-overlap], tail)), -0.95, 0.95)


def slap_samples(bodies):
    tracks = {name: preview_source(name) for name in SOURCES}
    take_numbers = defaultdict(int)
    for name, style, root, velocity, onset, length in TAKES:
        start = max(0, round(onset * RATE) - 100)
        clip = tracks[name][start:start + round(length * RATE)]
        tune = pitch_correction(clip, hz(root))
        body_key = min(bodies, key=lambda key: abs(key - root))
        body, body_tune = bodies[body_key]
        level = 0.114 if style == 2 else 0.103
        merged = join_attack(clip, body, body_key, body_tune, root, tune, level)
        loop = loop_points(merged, hz(root), tune, 0.47, 1.10)
        index = (style, root, velocity)
        take_numbers[index] += 1
        yield (*index, take_numbers[index]), merged, tune, loop


def build():
    fetch = runpy.run_path(str(Path(__file__).with_name("fetch-bass-recordings.py")))
    source = fetch["fetch_recordings"]()
    if "CC0 1.0 Universal" not in (source / "license").read_text(encoding="utf-8-sig"):
        raise ValueError("Unexpected Karoryfer sample license")

    entries = list(karoryfer_samples(source))
    bodies = {key: (audio, tune) for (style, key, velocity, take), audio, tune, _ in entries
              if style == 0 and velocity == 80 and take == 1}
    entries.extend(slap_samples(bodies))
    entries.sort(key=lambda entry: entry[0])
    counts = Counter(style for (style, _, _, _), _, _, _ in entries)
    if min(counts[0], counts[1]) < 250 or min(counts[2], counts[3]) < 12 or len(counts) != 7:
        raise ValueError(f"Incomplete bass bank: {counts}")
    if min(key for (style, key, _, _), _, _, _ in entries if style == 1) != 23:
        raise ValueError("The pick bank is missing the recorded B0")

    partial = BANK.with_suffix(".part")
    offsets = []
    offset = 0
    for index, audio, tune, (start, end, gain) in entries:
        offsets.append(RECORD.pack(*index, offset, len(audio), tune, start, end, gain))
        offset += len(audio)
    with partial.open("wb") as output:
        output.write(HEADER + struct.pack("<II", RATE, len(entries)))
        output.write(b"".join(offsets))
        for _, audio, _, _ in entries:
            output.write(np.round(audio * 32767.0).astype("<i2").tobytes())
    partial.replace(BANK)
    STAMP.write_bytes(VERSION)
    print(f"{len(entries)} playable samples, {BANK.stat().st_size / (1024 ** 2):.1f} MiB: {dict(counts)}")


if __name__ == "__main__":
    CACHE.mkdir(parents=True, exist_ok=True)
    if not BANK.is_file() or not STAMP.is_file() or STAMP.read_bytes() != VERSION:
        build()
    print(BANK)
