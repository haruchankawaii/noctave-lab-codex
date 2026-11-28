"""Prepare tuned solo voices, real unisons, and multisinger vowels for Noctave Voices."""

import argparse
from collections import defaultdict
from dataclasses import asdict, dataclass
from functools import lru_cache
import hashlib
import io
import json
from math import gcd
from pathlib import Path
import re
import shutil
import struct
from zipfile import ZipFile

import numpy as np
from scipy.fft import irfft, next_fast_len, rfft
from scipy.ndimage import median_filter
from scipy.signal import butter, resample_poly, sosfilt
import soundfile as sf

from voice_recordings import CHORAL, VOCALSET, WORK, Ranges, fetch_all


RATE = 44_100
ANALYSIS_RATE = 12_000
STEP = 0.010
WINDOW = 960
CROSSFADE = 2048
VOWELS = "aeiou"
CATALOG_VERSION = 1
BANK = WORK / "Voices.pcm"
INFO = WORK / "voices-bank.json"


@dataclass(frozen=True)
class Note:
    path: str
    singer: str
    vowel: str
    technique: str
    key: int
    begin: float
    end: float
    tuning: float
    quality: float


def sample_rate(signal, source, target):
    if source == target:
        return signal
    common = gcd(source, target)
    return resample_poly(signal, target // common, source // common, axis=0)


def hz_to_key(hertz):
    return 69. + 12. * np.log2(hertz / 440.)


def key_hz(key):
    return 440. * 2. ** ((key - 69.) / 12.)


def wav(archive, member):
    return sf.read(io.BytesIO(archive.read(member)), dtype="float32", always_2d=True)


def pitch_track(audio, rate):
    """Measure voicing and pitch in 10 ms steps without assuming MIDI roots."""
    audio = sample_rate(audio, rate, ANALYSIS_RATE)
    audio = sosfilt(butter(2, 52., fs=ANALYSIS_RATE, btype="highpass", output="sos"), audio).astype(np.float32)
    padded = np.pad(audio, (WINDOW // 2, WINDOW // 2))
    hop = round(STEP * ANALYSIS_RATE)
    windows = np.lib.stride_tricks.sliding_window_view(padded, WINDOW)[::hop]
    max_lag = 205
    lags = np.arange(1, max_lag + 1)
    nfft = next_fast_len(WINDOW * 2)
    pitches = []
    confidences = []
    power = []
    for start in range(0, len(windows), 256):
        frames = windows[start:start + 256]
        spectrum = rfft(frames, n=nfft, axis=1)
        correlation = irfft(np.abs(spectrum) ** 2, n=nfft, axis=1)[:, 1:max_lag + 1]
        energy = np.cumsum(frames ** 2, axis=1, dtype=np.float64)
        power.extend(energy[:, -1] / WINDOW)
        difference = np.maximum(0., energy[:, WINDOW - lags - 1] + energy[:, -1, None]
                                - energy[:, lags - 1] - 2. * correlation)
        yin = difference * lags / np.maximum(1e-12, np.cumsum(difference, axis=1))
        center = yin[:, 1:-1]
        minima = (center <= yin[:, :-2]) & (center < yin[:, 2:]) & (lags[1:-1] >= 10)
        preferred = minima & (center < 0.19)
        fallback = np.argmin(np.where(minima, center, np.inf), axis=1) + 1
        selected = np.where(preferred.any(axis=1), preferred.argmax(axis=1) + 1, fallback)
        rows = np.arange(len(frames))
        a, b, c = (yin[rows, selected + delta] for delta in (-1, 0, 1))
        interpolation = np.clip(0.5 * (a - c) / np.maximum(1e-9, a - 2. * b + c), -0.5, 0.5)
        pitches.extend(ANALYSIS_RATE / (selected + 1 + interpolation))
        confidences.extend(1. - b)
    return np.asarray(pitches), np.asarray(confidences), np.sqrt(power)


def pitch_segments(audio, rate, *, ensemble=False):
    pitch, clarity, rms = pitch_track(audio, rate)
    if not len(pitch):
        return
    pitch_keys = hz_to_key(pitch)
    floor = max(0.0006, float(np.percentile(rms, 90)) * (0.18 if ensemble else 0.12))
    voiced = (clarity > (0.69 if ensemble else 0.72)) & (rms > floor)
    keys = np.where(voiced, np.rint(pitch_keys), -1).astype(np.int16)
    keys = median_filter(keys, size=7, mode="nearest")
    changes = np.r_[0, np.flatnonzero(keys[1:] != keys[:-1]) + 1, len(keys)]
    minimum = 25 if ensemble else 23
    for start, stop in zip(changes, changes[1:]):
        key = int(keys[start])
        if not 33 <= key <= 93 or stop - start < minimum:
            continue
        acceptable = voiced[start:stop] & (np.abs(pitch_keys[start:stop] - key) < 0.8)
        if acceptable.sum() < (stop - start) * 0.78:
            continue
        sounded = pitch_keys[start:stop][acceptable]
        center = float(np.median(sounded))
        spread = float(np.percentile(sounded, 84) - np.percentile(sounded, 16))
        if abs(center - key) > 0.46 or spread > 0.83:
            continue
        strength = float(np.mean(clarity[start:stop][acceptable]))
        first = max(0., (int(start) + 1.4) * STEP)
        last = min(len(audio) / rate, (int(stop) - 1.8) * STEP)
        quality = min(2.5, last - first) * strength * (1. - min(0.8, spread * 0.50))
        yield key, first, last, float(2. ** ((key - center) / 12.)), quality


def catalog(archive, names):
    path = WORK / "vocalset-note-catalog.json"
    if path.is_file():
        cache = json.loads(path.read_text(encoding="utf-8"))
        if cache["version"] == CATALOG_VERSION and cache["files"] == len(names):
            print(f"Using {len(cache['notes'])} measured VocalSet note segments", flush=True)
            return [Note(**note) for note in cache["notes"]]
    notes = []
    audio_names = [name for name in names if "/inhaled/" not in name]
    for index, member in enumerate(audio_names, 1):
        singer, _, technique, filename = member.split("/")[1:]
        vowel = filename[-5].lower()
        if vowel not in VOWELS:
            continue
        audio, rate = wav(archive, member)
        for key, start, stop, tune, quality in pitch_segments(audio.mean(axis=1), rate):
            note = Note(member, singer, vowel, technique, key, start, stop, tune, quality)
            notes.append(note)
        if index % 110 == 0 or index == len(audio_names):
            print(f"Measured {index}/{len(audio_names)} VocalSet recordings", flush=True)
    if len(notes) < 1000:
        raise ValueError(f"Unexpectedly sparse VocalSet map ({len(notes)} segments)")
    path.write_text(json.dumps({"version": CATALOG_VERSION, "files": len(names),
                                "notes": [asdict(note) for note in notes]}, separators=(",", ":")),
                    encoding="utf-8")
    return notes


@dataclass
class Take:
    key: int
    velocity: int
    audio: np.ndarray
    tuning: float = 1.
    loop: bool = True
    fixed: bool = False


def fade_edges(audio, final_seconds=0.092):
    result = np.array(audio, dtype=np.float32, copy=True)
    if result.ndim == 1:
        result = result[:, None]
    front = min(len(result) // 8, round(RATE * 0.008))
    back = min(len(result) // 5, round(RATE * final_seconds))
    result[:front] *= np.linspace(0., 1., front, dtype=np.float32)[:, None]
    result[-back:] *= np.linspace(1., 0., back, dtype=np.float32)[:, None]
    return result


def loop_points(audio, hz):
    """Pick a phase-aligned overlap in the voiced body of the recording."""
    wave = audio.mean(axis=1)
    length = len(wave)
    period = RATE / hz
    span = int(min(length * 0.43, RATE * .91))
    start = max(CROSSFADE + 40, int(length * 0.28))
    end = start + round(max(1, round(span / period)) * period)
    if end >= length - 3 or end - start <= CROSSFADE:
        raise ValueError(f"Short loop for {hz:.1f} Hz, {length} frames")
    reference = wave[start - CROSSFADE:start]
    strength = float(np.dot(reference, reference))

    def similarity(shift):
        compare = wave[end + shift - CROSSFADE:end + shift]
        return float(2. * np.dot(reference, compare) / max(1e-9, strength + np.dot(compare, compare)))

    allowance = min(max(2, int(period * 0.55)), 155, length - end - 3, end - start - CROSSFADE - 1)
    return start, end + max(range(-allowance, allowance + 1), key=similarity)


def level(audio, loudness, cap=.87):
    start = len(audio) // 8
    stop = len(audio) * 5 // 8
    rms = np.sqrt(np.mean(audio[start:stop] ** 2))
    peak = float(np.max(np.abs(audio)))
    gain = min(float(loudness / max(1e-5, rms)), cap / max(1e-5, peak), 16.)
    return audio * gain


class VocalSetNotes:
    def __init__(self, archive, notes):
        self.archive = archive
        self.notes = notes
        self.by_singer = defaultdict(list)
        self.by_vowel = defaultdict(list)
        for note in notes:
            self.by_singer[note.singer].append(note)
            self.by_vowel[note.vowel].append(note)

    @lru_cache(maxsize=36)
    def recording(self, path):
        audio, rate = wav(self.archive, path)
        mono = audio.mean(axis=1)
        return sample_rate(mono, rate, RATE)

    def slice(self, note, max_seconds=2.79):
        audio = self.recording(note.path)
        first = round(note.begin * RATE)
        stop = round(min(note.end, note.begin + max_seconds) * RATE)
        return fade_edges(audio[first:stop], .064)

    def rank_singer(self, singers, technique):
        def merit(singer):
            notes = self.by_singer[singer]
            roots = {note.key for note in notes}
            length = sum(min(note.quality, .85) for note in notes if note.technique == technique)
            return (length * 0.30 + len(roots), len(notes), singer)
        return max(singers, key=merit)

    def solos(self):
        singers = [
            (("male1", "male5", "male6", "male10"), "straight"),
            (("male2", "male3", "male7", "male11"), "breathy"),
            (("female5", "female8"), "slow_piano"),
            (("female1", "female2", "female3", "female4", "female6", "female7", "female9"), "breathy"),
        ]
        dynamics = {"pp": 35, "breathy": 47, "slow_piano": 64, "straight": 82, "vibrato": 96, "forte": 115}
        for group, (eligible, preferred) in enumerate(singers):
            singer = self.rank_singer(eligible, preferred)
            for index, vowel in enumerate(VOWELS, 1):
                roots = defaultdict(list)
                for note in self.by_singer[singer]:
                    if note.vowel == vowel:
                        roots[note.key].append(note)
                chosen = []
                keys = sorted(roots)
                if len(keys) < 4:
                    raise ValueError(f"Sparse solo bank {singer} {vowel}")
                for key in keys:
                    if chosen and key - chosen[-1] < 2 and key != keys[-1]:
                        continue
                    chosen.append(key)
                takes = []
                for key in chosen:
                    ranked = sorted(roots[key], key=lambda note: (
                        note.quality + (0.29 if note.technique == preferred else 0.),
                        note.end - note.begin,
                    ), reverse=True)
                    keep = [ranked[0]]
                    other = next((note for note in ranked[1:]
                                  if note.path != keep[0].path and note.technique == keep[0].technique), None)
                    if other is None and key % 2 == 0:
                        other = next((note for note in ranked[1:]
                                      if note.technique in ("pp", "forte", "straight")
                                      and abs(dynamics[note.technique] - dynamics[keep[0].technique]) >= 21), None)
                    if other is not None:
                        keep.append(other)
                    for note in keep:
                        volume = .193 if note.technique == "forte" else .154 if note.technique == "pp" else .174
                        takes.append(Take(key, dynamics[note.technique],
                                          level(self.slice(note), volume), note.tuning))
                yield group * 5 + index, f"{singer} {vowel}", takes

    def choir_candidates(self, vowel, key, group, alternate):
        by_singer = defaultdict(list)
        for note in self.by_vowel[vowel]:
            register = "female" if note.singer.startswith("female") else "male"
            if group == 0 and register != "male" or group == 1 and register != "female":
                continue
            if abs(note.key - key) <= 4:
                by_singer[note.singer].append(note)
        preference = {"breathy": 1.05} if group == 3 else {"straight": .35, "vibrato": .20, "slow_piano": .18}

        def merit(note):
            return note.quality + preference.get(note.technique, 0.) - abs(note.key - key) * 0.31

        ordered = sorted((max(notes, key=merit) for notes in by_singer.values()),
                         key=merit, reverse=True)
        voices = ordered[:5]
        if alternate and len(ordered) > 5:
            voices = ordered[:3] + ordered[5:7]
        return voices

    def choirs(self):
        names = ["Low Choir", "High Choir", "Mixed Choir", "Breath Choir"]
        ranges = [(39, 68), (54, 82), (43, 82), (45, 80)]
        for group, (low, high) in enumerate(ranges):
            for index, vowel in enumerate(VOWELS, 1):
                takes = []
                for key in range(low, high + 1, 3):
                    alternates = 2 if group in (0, 1, 2) and key % 2 == 0 else 1
                    for alternate in range(alternates):
                        voices = self.choir_candidates(vowel, key, group, alternate)
                        if len(voices) < 2:
                            continue
                        takes.append(Take(key, 77, self.assemble(voices, key, group, alternate)))
                if len(takes) < 5:
                    raise ValueError(f"Too few choir samples for {names[group]} {vowel}")
                yield (group + 4) * 5 + index, f"{names[group]} {vowel}", takes

    def assemble(self, voices, key, group, alternate):
        time = np.arange(round(RATE * (2.40 if group == 2 else 2.17)), dtype=np.float64)
        result = np.zeros((len(time), 2), dtype=np.float32)
        positions = [-.7, .62, -.28, .25, .00]
        delays = [0., .015, .031, .008, .040]
        offsets = [0., 2.4, -3.1, 1.2, -1.7]
        for index, voice in enumerate(voices):
            audio = level(self.slice(voice), .14)
            start, end = loop_points(audio, key_hz(voice.key) / voice.tuning)
            phase = float(delays[(index + alternate) % len(delays)] * RATE)
            ratio = voice.tuning * 2. ** ((key - voice.key + .01 * offsets[index]) / 12.)
            playback = np.maximum(0., time - phase) * ratio
            frames = np.where(playback >= end, start + (playback - end) % (end - start), playback)
            source = np.arange(len(audio))
            blend = np.clip((frames - (end - CROSSFADE)) / CROSSFADE, 0., 1.)
            blend = blend * blend * (3. - 2. * blend)
            sampled = np.interp(frames, source, audio[:, 0])
            incoming = np.interp(frames - end + start, source, audio[:, 0])
            sampled += (incoming - sampled) * blend
            swing = positions[(index + alternate) % len(positions)]
            pan = np.array([(1. - swing) ** .5, (1. + swing) ** .5]) * .70710678
            envelope = np.clip((time - phase) / (RATE * (.047 + .008 * index)), 0., 1.)
            result += (sampled * envelope)[:, None] * pan[None, :]
        return level(fade_edges(result), .163 if group != 3 else .151)


def chapel_takes(archive, names):
    groups = defaultdict(list)
    for member in names:
        key = next(group for group in ("bajos", "contraalt", "soprano", "tenor")
                   if group in member.rsplit("/", 1)[-1].lower())
        groups[key].append(member)
    options = defaultdict(list)
    for group, paths in sorted(groups.items()):
        arrays = []
        for member in sorted(paths):
            source, rate = wav(archive, member)
            arrays.append(sample_rate(source.mean(axis=1), rate, RATE))
        shortest = min(map(len, arrays))
        group_mix = np.stack([audio[:shortest] for audio in arrays], axis=1)
        mono = group_mix.mean(axis=1)
        # The center of each stable unison is used to keep consonant changes
        # and neighboring words out of the playable notes.
        for key, first, last, tuning, confidence in pitch_segments(mono, RATE, ensemble=True):
            if last - first < .36:
                continue
            lo = round((first + .033) * RATE)
            hi = round(min(last - .034, first + 1.7) * RATE)
            sound = group_mix[lo:hi].copy()
            if sound.shape[0] < .27 * RATE:
                continue
            balance = np.maximum(.001, np.sqrt(np.mean(sound ** 2, axis=0)))
            if np.count_nonzero(balance > np.max(balance) * .18) < 3:
                continue
            sound *= np.minimum(1.85, np.median(balance) / balance)
            pan = np.array([[-.73, -.28, .33, .69]])
            left = sound @ np.sqrt((1. - pan[0]) * .5)
            right = sound @ np.sqrt((1. + pan[0]) * .5)
            stereo = level(fade_edges(np.column_stack((left, right))), .155)
            options[key].append((confidence, Take(key, 82, stereo, tuning)))
        print(f"Measured the four recorded {group} voices", flush=True)
    for key, takes in sorted(options.items()):
        for _, take in sorted(takes, key=lambda item: item[0], reverse=True)[:2]:
            yield take


def note_name(name):
    match = re.fullmatch(r"([a-g])(b?)(\d)", name)
    letter, flat, octave = match.groups()
    values = dict(zip("cdefgab", [0, 2, 4, 5, 7, 9, 11]))
    # Hadzi-Fia's filenames sit one octave above the recorded frequencies.
    return 12 * int(octave) + values[letter] - int(bool(flat))


def stable_tuning(audio, root, *, transition=False):
    pitches, clarity, envelope = pitch_track(audio, RATE)
    semitones = hz_to_key(pitches)
    valid = (np.abs(semitones - root) < 0.91) & (clarity > .7) & (envelope > envelope.max() * .10)
    if valid.sum() < 4:
        return 1., None
    if transition:
        window = np.convolve(valid.astype(np.int32), np.ones(7, dtype=np.int32), mode="valid")
        stable = np.flatnonzero(window >= 6)
        if not stable.size:
            return 1., None
        first = int(stable[0])
        steady = valid & (np.arange(len(valid)) >= first + 7)
        if steady.sum() >= 5:
            valid = steady
    else:
        first = int(np.flatnonzero(valid)[0])
    return float(2. ** ((root - np.median(semitones[valid])) / 12.)), first


def bass_takes(archive):
    for member in archive.namelist():
        if not member.endswith(".wav") or "/Samples/" not in member:
            continue
        pattern = re.fullmatch(r"vowel_a_([a-g]b?\d)(?:_(from([a-g]b?\d)|short_rr([1-4])))?\.wav",
                               member.rsplit("/", 1)[-1])
        if pattern is None:
            continue
        root = note_name(pattern[1])
        if pattern[3]:
            interval = root - note_name(pattern[3])
            if interval == 0 or abs(interval) > 4:
                continue
            style = 44 + (interval + 4 if interval < 0 else interval + 3)
        elif pattern[4]:
            style = 43
        else:
            style = 42
        raw, rate = wav(archive, member)
        audio = sample_rate(raw, rate, RATE)
        mono = audio.mean(axis=1)
        tuning, onset = stable_tuning(mono, root, transition=style >= 44)
        if onset is None and style >= 44:
            continue
        if style >= 44:
            first = round(max(0., onset * STEP - .076) * RATE)
            seconds = 1.60
        else:
            first = round(max(0., (onset or 0) * STEP - .067) * RATE)
            seconds = 2.82 if style == 42 else .86
        audio = audio[first:first + round(seconds * RATE)]
        if style != 43 and len(audio) < RATE * .265:
            continue
        yield style, Take(root, 83, level(fade_edges(audio), .16), tuning, style != 43)


def inhale_takes(archive, names):
    used = set()
    for path in names:
        if "/inhaled/" not in path:
            continue
        singer = path.split("/")[1]
        if singer in used:
            continue
        used.add(singer)
        audio, source_rate = wav(archive, path)
        mono = sample_rate(audio.mean(axis=1), source_rate, RATE)
        windows = len(mono) // 441
        powers = np.mean(mono[:windows * 441].reshape(-1, 441) ** 2, axis=1)
        start = max(0, min(int(np.argmax(powers)) - 31, windows - 75)) * 441
        take = mono[start:start + RATE * 2]
        key = 69 if singer.startswith("female") else 54
        yield Take(key, 78, level(fade_edges(take), .115), loop=False, fixed=True)


def build_bank(vocal_zip, vocal_names, notes, choir_zip, choral_names, hadzi_zip, build_id):
    vocalset = VocalSetNotes(vocal_zip, notes)
    bass = defaultdict(list)
    for style, take in bass_takes(hadzi_zip):
        bass[style].append(take)
    def sources():
        yield from vocalset.solos()
        yield from vocalset.choirs()
        yield 41, "Chapel Choir", list(chapel_takes(choir_zip, choral_names))
        for index in range(42, 52):
            yield index, "Hadzi-Fia", bass[index]
        yield 52, "VocalSet Inhales", list(inhale_takes(vocal_zip, vocal_names))
    data = WORK / "voices.payload"
    pending = BANK.with_suffix(".pending")
    offset = 0
    metadata = {}
    records = []
    try:
        with data.open("wb") as payload:
            for source, label, takes in sources():
                if not takes:
                    raise ValueError(f"Missing source {source} ({label})")
                for take in sorted(takes, key=lambda t: (t.key, t.velocity)):
                    audio = take.audio
                    if audio.shape[1] == 2 and np.max(np.abs(audio[:, 0] - audio[:, 1])) < np.max(np.abs(audio)) * .012:
                        audio = audio.mean(axis=1, keepdims=True)
                    flags = audio.shape[1] - 1 | (2 if take.fixed else 0)
                    loop = loop_points(audio, key_hz(take.key) / take.tuning) if take.loop else (0, 0)
                    pcm = np.rint(np.clip(audio, -.97, .97) * 32767.).astype("<i2")
                    records.append(struct.pack("<BBBBIIfII", source, take.key, take.velocity, flags,
                                               offset, len(pcm), take.tuning, *loop))
                    payload.write(pcm.tobytes())
                    offset += pcm.nbytes
                metadata[source] = {"label": label, "takes": len(takes), "keys": sorted({t.key for t in takes})}
                print(f"{source:2} {label}: {len(takes)} playable takes", flush=True)
        with pending.open("wb") as output, data.open("rb") as payload:
            output.write(struct.pack("<8sII", b"NCTVOX01", RATE, len(records)))
            output.writelines(records)
            shutil.copyfileobj(payload, output, length=1024 * 1024)
        pending.replace(BANK)
        INFO.write_text(json.dumps({"build": build_id, "takes": len(records), "bytes": BANK.stat().st_size,
                                    "sources": metadata}, indent=2) + "\n", encoding="utf-8")
        print(f"{len(records)} takes, {BANK.stat().st_size / 2**20:.1f} MiB", flush=True)
    finally:
        pending.unlink(missing_ok=True)
        data.unlink(missing_ok=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--analyze-only", action="store_true")
    args = parser.parse_args()
    WORK.mkdir(parents=True, exist_ok=True)
    digest = hashlib.sha256(Path(__file__).read_bytes())
    digest.update(Path(__file__).with_name("voice_recordings.py").read_bytes())
    build_id = digest.hexdigest()
    if not args.analyze_only and BANK.is_file() and INFO.is_file():
        cached = json.loads(INFO.read_text(encoding="utf-8"))
        if cached["build"] == build_id and cached["bytes"] == BANK.stat().st_size:
            print(f"Using {cached['takes']} verified Voices samples")
            return
    vocal_names, choral_names, hadzi = fetch_all()
    with Ranges(VOCALSET) as vocal, ZipFile(vocal) as vocal_zip:
        notes = catalog(vocal_zip, vocal_names)
        if args.analyze_only:
            return
        with Ranges(CHORAL) as choir, ZipFile(choir) as choir_zip, ZipFile(hadzi) as hadzi_zip:
            build_bank(vocal_zip, vocal_names, notes, choir_zip, choral_names, hadzi_zip, build_id)


if __name__ == "__main__":
    main()
