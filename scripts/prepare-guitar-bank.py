"""Build the Noctave Guitar bank from the published EG-IPT and Guitar-TECHS DI recordings."""

import hashlib
import io
import runpy
import shutil
import struct
import urllib.request
import warnings
import zipfile
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
CACHE = ROOT / "target" / "guitar-bank"
BANK = CACHE / "Electric Guitar.pcm"
SOURCE = "https://zenodo.org/records/14963133/files"
SHA256 = {
    "P1_techniques.zip": "1e4b80a464182d345e129f3e1158b6c05690c60b5f9be4bde3fb26f23263236e",
    "P2_techniques.zip": "05fc065c010add9e5348095d7198fdc45b967c657e3e12ef8afdb74808371816",
}
RATE = 48_000
OPEN = (40, 45, 50, 55, 59, 64)
FRETS = 23
HEADER = b"NCTGTR02"
VERSION = b"2\n"
STAMP = CACHE / "electric-guitar-bank-version.txt"
RECORD = struct.Struct("<BBBBIIfII")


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


def clean_di(signal, mains):
    import numpy as np
    from scipy.signal import butter, iirnotch, sosfilt

    filters = [*butter(2, 34.0, "highpass", fs=RATE, output="sos")]
    for frequency in range(mains, 301, mains):
        b, a = iirnotch(frequency, 90.0, RATE)
        filters.append(np.concatenate((b, a)))
    return sosfilt(np.asarray(filters, dtype=np.float32), signal)


def read_di(path, label):
    import numpy as np
    from scipy.io import wavfile

    with zipfile.ZipFile(path) as source:
        member = f"{path.stem}/audio/directinput/directinput_{label}.wav"
        rate, pcm = wavfile.read(io.BytesIO(source.read(member)))
    if rate != RATE or pcm.dtype.kind != "i":
        raise ValueError(f"Unexpected format for {member}")
    pcm = pcm if pcm.ndim == 1 else pcm[:, 0]
    signal = pcm.astype(np.float32) / np.float32(2 ** (8 * pcm.dtype.itemsize - 1))
    return clean_di(signal, 60)


def level_and_fade(audio, level, noise=0.000015, fade_in=36, fade_out=3000):
    import numpy as np

    block = 240
    padded = np.pad(audio, (0, -len(audio) % block))
    grains = padded.reshape(-1, block)
    power = np.sqrt(np.mean(grains * grains, axis=1))
    # Leave the notes above the measured noise floor intact. Expand gradually
    # below that floor so a long DI decay does not turn into amplified hiss.
    gain = np.clip((power / noise - 1.0) * 0.5, 0.0, 1.0)
    gain = np.maximum(gain, np.r_[gain[1:], gain[-1]])
    audio *= np.interp(np.arange(len(audio)), np.arange(len(gain)) * block, gain)
    attack = audio[:round(0.12 * RATE)]
    rms = float(np.sqrt(np.mean(attack * attack)))
    peak = float(np.max(np.abs(audio)))
    audio *= min(level / max(rms, 0.00016), 0.91 / max(peak, 0.00016), 250.0)
    audio[:fade_in] *= np.linspace(0.0, 1.0, fade_in)
    fade = min(len(audio) // 4, fade_out)
    audio[-fade:] *= np.linspace(1.0, 0.0, fade)
    return audio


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
    return level_and_fade(audio, 0.102 if muted else 0.090, fade_out=1600 if muted else 3000)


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


def muted_samples(player, audio):
    expected = 134 if player == 2 else 138
    if len(audio) != expected * 4 * RATE:
        raise ValueError(f"Unexpected length from player {player}")
    slot = 0
    for string, root in enumerate(OPEN):
        first_fret = int(player == 2 and 1 <= string <= 4)
        for fret in range(first_fret, FRETS):
            signal = cut(audio, slot * 4.0, True)
            yield (player - 1, 1, string, fret), signal, pitch_correction(signal, hz(root + fret), True), (0, 0)
            slot += 1


def harmonic_samples(player, audio):
    # P1 performed four nodes per string. P2 recorded five and there is a one-second lead-in.
    slots, lead_in, octave = (4, 0, 3) if player == 1 else (5, 1, 2)
    if len(audio) != (lead_in + slots * len(OPEN) * 4) * RATE:
        raise ValueError(f"Unexpected harmonics length from player {player}")
    for string, root in enumerate(OPEN):
        fundamental = hz(root)
        for mode, partial, position in [(2, 4, 0), (3, 3, 1), (4, 2, octave)]:
            signal = cut(audio, lead_in + (string * slots + position) * 4.0, False)
            yield (player - 1, mode, string, 0), signal, pitch_correction(signal, fundamental * partial, False), (0, 0)


def hz(key):
    return 440.0 * 2 ** ((key - 69) / 12)


def sg_di(path, seconds):
    import numpy as np
    from scipy.io import wavfile
    from scipy.signal import resample_poly

    with warnings.catch_warnings():
        warnings.filterwarnings("ignore", category=wavfile.WavFileWarning, message="Chunk .*not understood")
        rate, pcm = wavfile.read(path)
    if rate != RATE * 2 or pcm.dtype.kind != "i" or pcm.ndim != 1:
        raise ValueError(f"Unexpected DI format for {path}")
    mono = pcm[:round(seconds * rate)].astype(np.float32) / np.float32(2 ** (8 * pcm.dtype.itemsize - 1))
    return clean_di(resample_poly(mono, 1, 2), 50)


def string_and_take(path):
    _, _, take, string, _ = path.stem.split("_")
    return len(OPEN) - int(string[0]), (int(take.split("-")[1]) - 1) // 2


def loop_points(audio, frequency, tune, start_seconds, end_seconds):
    import numpy as np
    from scipy.signal import correlate

    start = round(start_seconds * RATE)
    period = RATE * tune / frequency
    expected = start + round(round((end_seconds * RATE - start) / period) * period)
    margin = round(period * 0.55)
    window = 1024
    if start < window or expected + margin >= len(audio) - 3000:
        return (0, 0)
    earlier = audio[start-window:start]
    later = audio[expected-margin-window:expected+margin]
    scores = correlate(later, earlier, mode="valid")
    end = expected - margin + int(scores.argmax())
    rms = float(np.sqrt(np.mean(audio[end-window:end] ** 2)))
    if rms < 0.0004:
        return (0, 0)
    return (start, end)


def sg_sustains(directory, pickup):
    import numpy as np

    slots = set()
    for path in sorted(directory.glob("*.wav")):
        string, fret = string_and_take(path)
        key = (string, fret)
        if key in slots or not 0 <= fret < FRETS:
            raise ValueError(f"Unexpected SG string/fret in {path}")
        slots.add(key)
        signal = sg_di(path, 3.5)
        noise = max(0.000008, float(np.sqrt(np.mean(signal[:240] ** 2))) * 2.3)
        threshold = float(np.max(np.abs(signal[:12_000]))) * 0.045
        hits = np.flatnonzero(np.abs(signal[:12_000]) > threshold)
        if not len(hits):
            raise ValueError(f"Missing SG note in {path}")
        start = max(0, int(hits[0]) - 64)
        audio = level_and_fade(signal[start:start + 160_800].copy(), 0.097, noise)
        frequency = hz(OPEN[string] + fret)
        tune = pitch_correction(audio, frequency, False)
        loop = loop_points(audio, frequency, tune, 1.86, 2.50)
        yield (pickup, 0, string, fret), audio, tune, loop
    if len(slots) != len(OPEN) * FRETS:
        raise ValueError(f"Incomplete SG sustain bank in {directory}")


def spectral_power(spectrum, frequency, size):
    import numpy as np

    energy = np.zeros(len(spectrum))
    for harmonic in range(2, 9):
        bin_center = frequency * harmonic * size / RATE
        low = round(bin_center * 0.993)
        high = max(low + 1, round(bin_center * 1.007))
        energy += np.max(spectrum[:, low:high+1], axis=1) ** 2 / harmonic
    return energy


def legato_onset(audio, source, target):
    import numpy as np
    from scipy.fft import rfft

    size, hop, grain = 8192, 360, 3072
    start = 9600
    segment = audio[start:42_240]
    if len(segment) < grain + 2 * hop:
        return None
    windows = np.lib.stride_tricks.sliding_window_view(segment, grain)[::hop]
    spectrum = np.abs(rfft(windows * np.hanning(grain).astype(np.float32), n=size))
    old = spectral_power(spectrum, source, size)
    new = spectral_power(spectrum, target, size)
    better = (new > old * 1.35) & (new > max(float(new.max()) * 0.09, 0.00001))
    success = np.flatnonzero(better[:-2] & better[1:-1] & better[2:])
    if not len(success):
        return None
    index = int(success[0])
    center = start + index * hop + grain // 2
    # Find the transient around the cross-over, leaving several ms for the
    # crossfade from the old note. The original picked note is never reused.
    delta = np.diff(audio[center - 840:center + 481])
    return center - 840 + int(np.argmax(np.abs(delta))) - 168, float(new[index:index+3].max())


def extend_legato(attack, ordinary, fret_frequency, tune, ordinary_tune):
    import numpy as np
    from scipy.signal import correlate

    overlap = 1024
    join = min(len(attack), 9_120)
    reference = attack[join-overlap:join]
    frames = round(0.83 * RATE) - join + overlap
    step = ordinary_tune / tune
    first = round(0.18 * RATE)
    margin = round(RATE / fret_frequency)
    positions = first + np.arange(-margin, frames + margin) * step
    tail = np.interp(positions, np.arange(len(ordinary)), ordinary)
    alignment = int(np.argmax(correlate(tail[:2 * margin + overlap], reference, mode="valid")))
    tail = tail[alignment:alignment + frames].astype(np.float32)
    rms = float(np.linalg.norm(reference) / max(np.linalg.norm(tail[:overlap]), 0.0001))
    tail *= np.clip(rms, 0.08, 1.6)
    fade = np.linspace(0.0, 1.0, overlap)
    tail[:overlap] = reference * (1.0 - fade) + tail[:overlap] * fade
    merged = np.concatenate((attack[:join-overlap], tail))
    merged[-3000:] *= np.linspace(1.0, 0.0, 3000)
    return np.clip(merged, -0.95, 0.95)


def sg_legato(directory, pickup, mode, sustains):
    import numpy as np

    takes = {}
    for path in sorted(directory.glob("*.wav")):
        string, order = string_and_take(path)
        if pickup == 0 and mode == 5 and string == 3:
            # The bridge hammer-ons on the G string start at take 122.
            order -= 60
        if not 0 <= order < 60:
            continue
        base, interval = divmod(order, 3)
        source, target = (base, base + interval + 1) if mode == 5 else (base + 3 - interval, base)
        frequency = hz(OPEN[string] + target)
        signal = sg_di(path, 1.35)
        onset = legato_onset(signal, hz(OPEN[string] + source), frequency)
        if onset is None:
            continue
        start, power = onset
        audio = signal[start:start + 11_520].copy()
        if len(audio) < 6720:
            continue
        # The velocity of the destination note controls playback. Retain the
        # difference between a picked transient and a hammer or pull-off.
        quality = power / abs(source - target) ** 0.35
        key = (pickup, mode, string, target)
        if key in takes and takes[key][0] >= quality:
            continue
        noise = max(0.000008, float(np.sqrt(np.mean(signal[:240] ** 2))) * 2.3)
        audio = level_and_fade(audio, 0.084, noise, fade_in=192, fade_out=1)
        tune = pitch_correction(audio, frequency, False)
        ordinary, ordinary_tune = sustains[(string, target)]
        audio = extend_legato(audio, ordinary, frequency, tune, ordinary_tune)
        loop = loop_points(audio, frequency, tune, 0.37, 0.72)
        takes[key] = (quality, audio, tune, loop)
    if len(takes) < 90:
        raise ValueError(f"Insufficient verified legato takes in {directory}: {len(takes)}")
    print(f"{directory.parent.name} / {directory.name}: {len(takes)} playable transitions", flush=True)
    for key, (_, audio, tune, loop) in sorted(takes.items()):
        yield key, audio, tune, loop


def build():
    import numpy as np

    egipt = runpy.run_path(str(Path(__file__).with_name("fetch-egipt-guitar.py")))
    source = egipt["fetch_recordings"]()
    normal = []
    for pickup, name in enumerate(egipt["PICKUPS"]):
        directory = source / name
        picked = list(sg_sustains(directory / "ordinario", pickup))
        sustains = {(string, fret): (audio, tune) for (_, _, string, fret), audio, tune, _ in picked}
        normal.extend(picked)
        normal.extend(sg_legato(directory / "hammer-on", pickup, 5, sustains))
        normal.extend(sg_legato(directory / "pull-off", pickup, 6, sustains))

    entries = []
    offset = 0
    temporary = BANK.with_suffix(".partial")
    count = len(normal) + 2 * (len(OPEN) * FRETS + 3 * len(OPEN)) - 4

    def write_samples(samples, output):
        nonlocal offset
        for (guitar, mode, string, fret), audio, tune, (start, end) in samples:
            entries.append(RECORD.pack(guitar, mode, string, fret, offset, len(audio), tune, start, end))
            output.write(np.round(audio * 32767.0).astype("<i2").tobytes())
            offset += len(audio)

    with temporary.open("wb") as output:
        output.write(HEADER + struct.pack("<II", RATE, count))
        output.write(bytes(RECORD.size * count))
        write_samples(normal, output)
        for player in (1, 2):
            techniques = archive(f"P{player}_techniques.zip")
            for label, sampler in (
                ("PalmMute", muted_samples),
                ("Harmonics", harmonic_samples),
            ):
                write_samples(sampler(player, read_di(techniques, label)), output)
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
