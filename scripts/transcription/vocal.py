"""Verify the fundamental of a vocal melody before accepting neural partials."""
from __future__ import annotations

import math
import numpy as np
from scipy.ndimage import gaussian_filter1d, maximum_filter1d, binary_closing
from scipy.signal import resample_poly

from sustained import transcribe as transcribe_sustained

VERSION = "1.0.0"
RATE = 8000
HOP = 80
FRAME = 2048


def fundamental_support(notes, tracks):
    """Keep a neural event only when the sung fundamental supports its pitch.

    This is a vocal-melody profile. Harmonics of one singer can have independent
    amplitude during vowel changes, so envelope correlation alone is insufficient.
    Stereo channels retain independent evidence rather than cancelling in mono.
    """
    accepted = []
    for note in notes:
        supports = []
        for channel in note["channels"]:
            times, pitches, voiced = tracks[channel]
            start = note["start_seconds"]
            end = start + note["duration_seconds"]
            region = (times >= start + min(.04, note["duration_seconds"] * .15)) & (times < end)
            valid = region & np.isfinite(pitches) & (voiced >= .1)
            if valid.sum() < 3:
                continue
            match = np.abs(pitches[valid] - note["pitch"]) <= .65
            # Short phrase edges have uncertain F0; require agreement among the
            # measured voiced frames and a meaningful fraction of the note.
            if float(np.mean(match)) >= .60 and valid.sum() / max(1, region.sum()) >= .30:
                supports.append(channel)
        if supports:
            candidate = dict(note)
            candidate["channels"] = supports
            accepted.append(candidate)
    # Each channel's vocal-melody profile has one fundamental at a time. Neural
    # release tails may extend beyond a new syllable/pitch; trim those tails
    # without applying a monophonic restriction to piano, strings or wind.
    for channel in tracks:
        line = sorted([note for note in accepted if channel in note["channels"]], key=lambda note: note["start_seconds"])
        for index, note in enumerate(line[:-1]):
            following = line[index + 1]["start_seconds"]
            if following > note["start_seconds"]:
                note["duration_seconds"] = min(note["duration_seconds"], following - note["start_seconds"])
    return [note for note in accepted if note["duration_seconds"] >= .003]


def _fundamental(signal, progress, check_cancel, channel):
    import librosa
    dt = HOP / RATE
    frames = math.ceil(len(signal) / HOP)
    levels = np.array([np.sqrt(np.mean(signal[start:start + HOP].astype(np.float64) ** 2))
                       for start in range(0, len(signal), HOP)])
    smooth = gaussian_filter1d(levels, .2 / dt)
    threshold = max(1e-5, float(np.percentile(smooth, 95)) * .005)
    active = smooth > threshold
    active = binary_closing(active, structure=np.ones(20, dtype=bool))
    active = maximum_filter1d(active.astype(np.uint8), size=51) > 0
    changes = np.diff(np.pad(active.astype(np.int8), (1, 1)))
    regions = list(zip(np.flatnonzero(changes == 1), np.flatnonzero(changes == -1)))
    pitches = np.full(frames, np.nan)
    voiced = np.zeros(frames)
    tasks = [(start, min(end, start + 3000)) for lo, end in regions for start in range(lo, end, 3000)]
    for index, (lo, hi) in enumerate(tasks):
        check_cancel()
        begin = max(0, lo - 26)
        finish = min(frames, hi + 26)
        segment = signal[begin * HOP:min(len(signal), finish * HOP)]
        if len(segment) < FRAME:
            segment = np.pad(segment, (0, FRAME - len(segment)))
        f0, _, probability = librosa.pyin(segment, fmin=32.7032, fmax=2093.0045,
                                          sr=RATE, frame_length=FRAME, hop_length=HOP,
                                          center=True, fill_na=np.nan)
        values = 69 + 12 * np.log2(f0 / 440)
        first = lo - begin
        count = min(hi - lo, len(values) - first)
        pitches[lo:lo + count] = values[first:first + count]
        voiced[lo:lo + count] = probability[first:first + count]
        progress({"phase": "analysis", "percent": 100 * (index + 1) / max(1, len(tasks)),
                  "message": f"Verifying sung fundamentals in channel {channel + 1}"})
        check_cancel()
    return np.arange(frames) * dt, pitches, voiced


def transcribe(audio, sample_rate, assets_dir, device, progress, check_cancel, work_dir):
    # Neural onset/offset and stereo candidate evidence are shared with the wind
    # decoder; fundamental verification removes singer partials, not real piano
    # or string voices in their respective polyphonic profiles.
    def neural_progress(event):
        event = dict(event)
        if event.get("phase") == "analysis":
            event["percent"] *= .70
        progress(event)
    result = transcribe_sustained(audio, sample_rate, assets_dir, device, neural_progress, check_cancel, work_dir, role="vocal")
    divisor = math.gcd(sample_rate, RATE)
    samples = resample_poly(audio, RATE // divisor, sample_rate // divisor, axis=0).astype(np.float32)
    tracks = {}
    channels = [0] if np.array_equal(samples[:, 0], samples[:, 1]) else [0, 1]
    for processed, channel in enumerate(channels):
        def vocal_progress(event):
            event = dict(event)
            event["percent"] = 70 + 30 * (processed + event["percent"] / 100) / len(channels)
            progress(event)
        tracks[channel] = _fundamental(samples[:, channel], vocal_progress, check_cancel, channel)
    if len(channels) == 1:
        tracks[1] = tracks[0]
    raw_count = len(result["notes"])
    result["notes"] = fundamental_support(result["notes"], tracks)
    progress({"phase": "analysis", "percent": 100, "message": "Sung fundamental evidence verified"})
    result["model"]["vocal_fundamental_verification"] = {
        "method": "pYIN", "version": VERSION, "sample_rate": RATE,
        "hop_samples": HOP, "frame_samples": FRAME,
        "neural_candidates": raw_count, "fundamental_supported_candidates": len(result["notes"]),
    }
    result["warnings"].append("The vocal melody profile verifies one sung fundamental per channel; overlapping singers need a polyphonic source profile.")
    return result
