"""Polyphonic sustained-source transcription with pitch-specific articulation.

The small official Basic Pitch ONNX network supplies independent note, onset and
contour evidence for all 88 pitches. Acoustic evidence retains the original
channel's level and timing; left and right are never averaged. Frame timestamps
come from each window's actual sample offset, rather than flattening windows at
a nominal frame rate (43844 - 30 * 256 is not an integer number of hops).
"""
from __future__ import annotations

import hashlib
import math
import os
from pathlib import Path
import uuid
import zipfile

import numpy as np
from scipy.ndimage import gaussian_filter1d, maximum_filter1d, median_filter
from scipy.signal import find_peaks, resample_poly


RATE = 22050
MODEL_SAMPLES = 43844
MODEL_FRAMES = 172
FRAME_HOP = 256
OVERLAP_FRAMES = 30
TRIM = OVERLAP_FRAMES // 2
MODEL_HOP = MODEL_SAMPLES - OVERLAP_FRAMES * FRAME_HOP
PAD = TRIM * FRAME_HOP
FIRST_PITCH = 21
N_PITCHES = 88
STFT_HOP = 256
N_FFT = 8192
WINDOW = 4096
MIN_NOTE = 0.065
CACHE_VERSION = 1
ADAPTER_VERSION = "1.2.3"
DECODER_PARAMETERS = {
    "minimum_note_seconds": MIN_NOTE,
    "activity_rms_percentile": 95,
    "activity_relative_gate": .005,
    "minimum_activity_rms": 1e-5,
    "activity_smoothing_seconds": .060,
    "activity_confirmation_seconds": .200,
    "reattack_brightness_renewal_ratio": 1.65,
    "wind_brightness_onset_threshold": .70,
    "vocal_brightness_onset_threshold": .30,
}
MODEL_SHA256 = "2c3c1d144bfa61ad236e92e169c13535c880469a12a047d4e73451f2c059a0ec"


def _emit(progress, phase, percent, message):
    if progress is not None:
        progress({"phase": phase, "percent": float(np.clip(percent, 0, 100)), "message": message})


def _runs(active):
    edges = np.diff(np.r_[False, active, False].astype(np.int8))
    return zip(np.flatnonzero(edges == 1), np.flatnonzero(edges == -1))


def _digest(path):
    digest = hashlib.sha256()
    with Path(path).open("rb") as stream:
        while block := stream.read(1024 * 1024):
            digest.update(block)
    return digest.hexdigest()


def _window_times(window_number):
    """Actual input-window origin plus CQT's 256-sample frame positions."""
    return (window_number * MODEL_HOP + np.arange(TRIM, MODEL_FRAMES - TRIM) * FRAME_HOP - PAD) / RATE


def _load_window_cache(path, audio_hash, model_hash):
    try:
        if path.is_symlink() or path.with_suffix(".sha256").is_symlink() or path.stat().st_size > 1024 * 1024:
            return None
        with path.with_suffix(".sha256").open("r", encoding="ascii") as stream:
            checksum = stream.read(65).strip()
        if len(checksum) != 64 or checksum != _digest(path):
            return None
        with zipfile.ZipFile(path) as archive:
            if len(archive.infolist()) != 6 or sum(item.file_size for item in archive.infolist()) > 1024 * 1024:
                return None
        with np.load(path, allow_pickle=False) as cache:
            if (int(cache["version"]) != CACHE_VERSION or str(cache["audio_hash"]) != audio_hash
                    or str(cache["model_hash"]) != model_hash):
                return None
            result = {name: cache[name].copy() for name in ("note", "onset", "contour")}
        _check_output(result)
        return result
    except (OSError, ValueError, KeyError, EOFError, UnicodeError, zipfile.BadZipFile):
        return None


def _save_window_cache(path, output, audio_hash, model_hash):
    temporary = path.with_name(path.name + "." + uuid.uuid4().hex + ".partial")
    checksum_temporary = temporary.with_suffix(".sha256.partial")
    try:
        with temporary.open("xb") as stream:
            np.savez_compressed(stream, version=np.array(CACHE_VERSION), audio_hash=np.array(audio_hash),
                                model_hash=np.array(model_hash), **output)
        checksum_temporary.write_text(_digest(temporary), encoding="ascii")
        os.replace(temporary, path)
        os.replace(checksum_temporary, path.with_suffix(".sha256"))
    finally:
        temporary.unlink(missing_ok=True)
        checksum_temporary.unlink(missing_ok=True)


def _check_output(output):
    for name, width in (("note", N_PITCHES), ("onset", N_PITCHES), ("contour", 3 * N_PITCHES)):
        value = np.asarray(output[name])
        if value.shape != (MODEL_FRAMES, width) or not np.isfinite(value).all():
            raise ValueError("Basic Pitch returned invalid " + name + " frames")
        if value.min() < -0.0001 or value.max() > 1.0001:
            raise ValueError("Basic Pitch returned out-of-range probabilities")


def _session(model_path):
    import onnxruntime as ort
    options = ort.SessionOptions()
    options.intra_op_num_threads = 2
    options.inter_op_num_threads = 1
    return ort.InferenceSession(str(model_path), options, providers=["CPUExecutionProvider"])


def _infer_channel(signal, session, model_hash, channel, work_dir, check_cancel, progress,
                   completed_before=0, total_windows=None):
    padded = np.pad(signal, (PAD, 0))
    count = math.ceil(len(padded) / MODEL_HOP)
    total_windows = total_windows or count
    output = {name: [] for name in ("note", "onset", "contour")}
    times = []
    work_dir.mkdir(parents=True, exist_ok=True)
    for index, position in enumerate(range(0, len(padded), MODEL_HOP)):
        check_cancel()
        chunk = np.zeros(MODEL_SAMPLES, dtype=np.float32)
        available = padded[position:position + MODEL_SAMPLES]
        chunk[:len(available)] = available
        audio_hash = hashlib.sha256(chunk.tobytes()).hexdigest()
        path = work_dir / f"basic-channel-{channel}-window-{index:06d}.npz"
        result = _load_window_cache(path, audio_hash, model_hash)
        cached = result is not None
        if result is None:
            values = session.run(["StatefulPartitionedCall:1", "StatefulPartitionedCall:2",
                                  "StatefulPartitionedCall:0"],
                                 {"serving_default_input_2:0": chunk[None, :, None]})
            result = {name: np.asarray(value[0], dtype=np.float32)
                      for name, value in zip(output, values)}
            _check_output(result)
            check_cancel()
            _save_window_cache(path, result, audio_hash, model_hash)
        frame_times = _window_times(index)
        keep = frame_times < len(signal) / RATE
        times.append(frame_times[keep])
        for name in output:
            output[name].append(result[name][TRIM:MODEL_FRAMES - TRIM][keep])
        _emit(progress, "inference", 100 * (completed_before + index + 1) / total_windows,
              f"Basic Pitch channel {channel + 1}: window {index + 1}/{count}" + (" (reused)" if cached else ""))
    output = {name: np.concatenate(parts) for name, parts in output.items()}
    output["times"] = np.concatenate(times)
    if len(output["times"]) > 1 and np.any(np.diff(output["times"]) <= 0):
        raise ValueError("Basic Pitch windows did not produce increasing source times")
    return output


def _acoustic_features(signal, check_cancel, progress=None, completed_before=0, total_blocks=None):
    """Bounded STFT blocks on one shared source grid; no all-song spectrogram."""
    count = math.ceil(len(signal) / STFT_HOP)
    times = np.arange(count, dtype=np.float64) * STFT_HOP / RATE
    features = {name: np.zeros((N_PITCHES, count), np.float32) for name in ("env", "harm")}
    features.update(t=times, rms=np.zeros(count, np.float32), breath=np.zeros(count, np.float32))
    padded = np.pad(signal, (WINDOW // 2, WINDOW // 2 + STFT_HOP))
    windows = np.lib.stride_tricks.sliding_window_view(padded, WINDOW)
    taper = np.hanning(WINDOW).astype(np.float32)
    frequency = np.fft.rfftfreq(N_FFT, 1 / RATE)
    pitches = np.arange(FIRST_PITCH, FIRST_PITCH + N_PITCHES)
    fundamentals = 440 * 2 ** ((pitches - 69) / 12)
    bands = [np.flatnonzero(np.abs(frequency - hz) < max(2.8, hz * .018)) for hz in fundamentals]
    harmonics = [[np.flatnonzero(np.abs(frequency - hz * order) < max(2.8, hz * order * .015))
                  for order in (2, 3, 4)] for hz in fundamentals]
    high = (frequency > 2500) & (frequency < 8500)
    block_count = math.ceil(count / 512)
    total_blocks = total_blocks or block_count
    for block, low in enumerate(range(0, count, 512)):
        check_cancel()
        high_frame = min(low + 512, count)
        spectrum = np.abs(np.fft.rfft(windows[low * STFT_HOP:high_frame * STFT_HOP:STFT_HOP]
                                    * taper, n=N_FFT, axis=1)).astype(np.float32) / taper.sum()
        power = spectrum * spectrum
        for pitch, band in enumerate(bands):
            features["env"][pitch, low:high_frame] = np.sqrt(power[:, band].sum(axis=1))
            harmonic_power = sum((power[:, selected].sum(axis=1) for selected in harmonics[pitch]),
                                 np.zeros(high_frame - low, np.float32))
            features["harm"][pitch, low:high_frame] = np.sqrt(harmonic_power)
        features["rms"][low:high_frame] = np.sqrt(power.sum(axis=1))
        features["breath"][low:high_frame] = np.sqrt(power[:, high].sum(axis=1))
        _emit(progress, "analysis", 100 * (completed_before + block + 1) / total_blocks,
              "Measuring pitch-specific energy and attacks")
    return features


def _align_evidence(raw, features):
    times = features["t"]
    result = dict(features)
    for name in ("note", "onset"):
        result[name] = np.stack([np.interp(times, raw["times"], raw[name][:, pitch], left=0, right=0)
                                 for pitch in range(N_PITCHES)]).astype(np.float32)
    # A contour bin is one third of a semitone; a pitch's central bin is 3*pi.
    contour = np.stack([raw["contour"][:, max(0, 3 * pitch - 1):min(3 * pitch + 2, 3 * N_PITCHES)].max(axis=1)
                        for pitch in range(N_PITCHES)], axis=1)
    result["contour"] = np.stack([np.interp(times, raw["times"], contour[:, pitch], left=0, right=0)
                                    for pitch in range(N_PITCHES)]).astype(np.float32)
    return result


def _reattacks(evidence, pitch, lo, hi, role):
    """Neural peaks need a renewed acoustic attack, not just wind vibrato."""
    dt = STFT_HOP / RATE
    smooth = lambda value, seconds: gaussian_filter1d(value, max(.35, seconds / dt))
    fundamental = smooth(evidence["env"][pitch], .012)
    harmonic = smooth(evidence["harm"][pitch], .012)
    specific = np.sqrt(fundamental ** 2 + .25 * harmonic ** 2)
    onset = evidence["onset"][pitch]
    amplitude = smooth(evidence["rms"], .025)
    brightness = smooth(evidence["breath"], .025) / np.maximum(amplitude, 1e-8)
    peaks, _ = find_peaks(onset[lo:hi], height=.44, prominence=.12, distance=max(1, round(.10 / dt)))
    peaks = peaks + lo
    peaks = peaks[(peaks - lo > .075 / dt) & (hi - peaks > MIN_NOTE / dt)]
    spacing = np.diff(peaks) * dt
    periodic = (len(peaks) >= 4 and .12 < np.median(spacing) < .35
                and np.std(spacing) / max(np.mean(spacing), 1e-8) < .30)
    cuts = []
    for attack in peaks:
        low = max(lo, attack - round(.10 / dt))
        valley = low + int(np.argmin(specific[low:attack + 1]))
        before = specific[max(lo, valley - round(.14 / dt)):valley]
        after = specific[valley:min(hi, valley + round(.14 / dt))]
        if not len(before) or not len(after):
            continue
        depth = float(specific[valley] / max(min(before.max(), after.max()), 1e-9))
        earlier = brightness[max(lo, attack - round(.22 / dt)):max(lo + 1, attack - round(.08 / dt))]
        following = brightness[min(hi - 1, attack + round(.02 / dt)):min(hi, attack + round(.12 / dt))]
        renewal = (float(np.median(following) / max(np.median(earlier), 1e-8))
                   if len(earlier) and len(following) else 1.0)
        height = float(onset[attack])
        renewed = depth < .55 and height > .35
        # Wind tone color can brighten during one uninterrupted breath. Without
        # a pitch-specific interruption, require a strong learned attack too.
        # Vocal phonemes have different spectral changes; retain their existing
        # candidate policy before the separate sung-fundamental verification.
        if role in ("flute", "wind", "auto"):
            renewed |= (renewal > DECODER_PARAMETERS["reattack_brightness_renewal_ratio"]
                        and height >= DECODER_PARAMETERS["wind_brightness_onset_threshold"])
        elif role == "vocal":
            renewed |= (renewal > DECODER_PARAMETERS["reattack_brightness_renewal_ratio"]
                        and height > DECODER_PARAMETERS["vocal_brightness_onset_threshold"])
        # Regular tonguing can be periodic too. A short, deep pitch-specific
        # interruption followed by a quick recovery and a strong learned attack
        # is different evidence from a smooth vibrato/amplitude oscillation.
        # Measure the local interruption on the same pitch, not a bass/other
        # instrument's global attack.
        short_interruption = False
        if periodic and depth < .50 and height >= .70:
            baseline = max(min(before.max(), after.max()), 1e-9)
            dip_left = dip_right = valley
            while dip_left > low and specific[dip_left - 1] < .75 * baseline:
                dip_left -= 1
            while dip_right + 1 < min(hi, attack + round(.08 / dt)) and specific[dip_right + 1] < .75 * baseline:
                dip_right += 1
            recovered = np.flatnonzero(specific[valley:min(hi, valley + round(.07 / dt))] >= .85 * baseline)
            short_interruption = ((dip_right - dip_left + 1) * dt <= .075
                                  and len(recovered) > 0 and recovered[0] * dt <= .055)
        if periodic and not (depth < .22 or renewal > 2.5 or short_interruption):
            renewed = False
        if not renewed:
            continue
        if depth < .55:
            selected = valley
        else:
            low = max(lo, attack - round(.08 / dt))
            rise = np.diff(amplitude[low:attack + 1])
            if len(rise) and rise.max() > .001 * max(float(amplitude[low:attack + 1].max()), 1e-8):
                selected = low + int(np.argmax(rise))
            else:
                noise_rise = np.diff(brightness[low:attack + 1])
                selected = low + int(np.argmax(noise_rise)) if len(noise_rise) else attack
        if selected - lo < MIN_NOTE / dt or hi - selected < MIN_NOTE / dt:
            continue
        if cuts and selected - cuts[-1] < .10 / dt:
            continue
        cuts.append(selected)
    return cuts


def _key_release(evidence, pitch, start, end, role):
    """A sustained wind tone's exponential room tail is not a held MIDI key.

    Detect a final, unrecovered loss of energy *and* neural note support. Short
    vibrato troughs recover in the lookahead and therefore keep the key held.
    Strings retain their independent releases because ensemble envelopes do not
    provide the same single-player evidence.
    """
    if role not in ("flute", "wind", "vocal", "auto"):
        return end
    dt = STFT_HOP / RATE
    envelope = gaussian_filter1d(evidence["env"][pitch], .025 / dt)
    probability = gaussian_filter1d(evidence["note"][pitch], .025 / dt)
    earliest = max(start + round(.10 / dt), end - round(.65 / dt))
    span = max(2, round(.20 / dt))
    for index in range(earliest, end):
        before = slice(max(start, index - span), index)
        after = slice(index, min(len(envelope), index + span))
        peak = float(np.max(envelope[before]))
        previous_probability = float(np.max(probability[before]))
        if (envelope[index] < .72 * peak and np.max(envelope[after]) < .80 * peak
                and probability[index] < .82 * previous_probability
                and np.max(probability[after]) < .90 * previous_probability):
            return index
    return end


def _harmonic_ghost(evidence, pitch, lo, hi):
    """Reject a weak co-moving partial only with several independent checks.

    A lower pitch's presence is never enough: a real octave with an independent
    envelope or strong upper-pitch evidence survives.
    """
    probability = evidence["note"][pitch, lo:hi]
    onset = evidence["onset"][pitch, lo:hi]
    contour = evidence["contour"][pitch, lo:hi]
    if probability.max() >= .55 or onset.max() >= .45 or contour.max() >= .60:
        return False
    own = evidence["env"][pitch, lo:hi]
    for lower in range(pitch):
        ratio = 2 ** ((pitch - lower) / 12)
        order = round(ratio)
        if not (2 <= order <= 5 and abs(1200 * np.log2(ratio / order)) < 22):
            continue
        lower_prob = evidence["note"][lower, lo:hi]
        lower_env = evidence["env"][lower, lo:hi]
        if np.mean(lower_prob > .4) < .80 or np.mean(lower_env ** 2) < np.mean(own ** 2):
            continue
        present = (own > own.max() * .10) & (lower_env > lower_env.max() * .10)
        if present.sum() < 5 or np.std(own[present]) < 1e-9 or np.std(lower_env[present]) < 1e-9:
            continue
        correlation = np.corrcoef(own[present], lower_env[present])[0, 1]
        relative = own[present] / np.maximum(lower_env[present], 1e-9)
        if correlation > .96 and np.std(relative) / max(np.mean(relative), 1e-9) < .18:
            # The region's onset/release must also follow the lower pitch.
            span = slice(max(0, lo - 6), min(evidence["env"].shape[1], hi + 6))
            upper_mask = evidence["env"][pitch, span] > own.max() * .15
            lower_mask = evidence["env"][lower, span] > lower_env.max() * .15
            if np.mean(upper_mask == lower_mask) > .90:
                return True
    return False


def _segment(evidence, duration, channel, role, check_cancel):
    times = evidence["t"]
    if not len(times):
        return []
    dt = STFT_HOP / RATE
    notes = []
    release = .35 if role == "strings" else .16
    # Neural log-frequency inputs are level-invariant. Almost silent separator
    # residue can consequently receive strong pitch scores. Gate *channel*
    # activity, rather than each pitch: a quiet upper voice over a loud bass
    # remains eligible, and each stereo side retains its own dynamic range.
    channel_rms = gaussian_filter1d(evidence["rms"], DECODER_PARAMETERS["activity_smoothing_seconds"] / dt)
    activity_threshold = max(DECODER_PARAMETERS["minimum_activity_rms"],
                             float(np.percentile(channel_rms, DECODER_PARAMETERS["activity_rms_percentile"]))
                             * DECODER_PARAMETERS["activity_relative_gate"])
    confirmation = gaussian_filter1d(evidence["rms"], DECODER_PARAMETERS["activity_confirmation_seconds"] / dt)
    audible = (channel_rms >= activity_threshold) & (confirmation >= activity_threshold)
    for pitch in range(N_PITCHES):
        check_cancel()
        probability = median_filter(evidence["note"][pitch], size=3)
        envelope = gaussian_filter1d(evidence["env"][pitch], .012 / dt)
        local_probability = maximum_filter1d(probability, size=max(3, round(6 / dt) | 1))
        local_energy = maximum_filter1d(envelope, size=max(3, round(6 / dt) | 1))
        threshold = np.clip(.42 * local_probability, .26, .46)
        seed = (probability >= threshold) & (envelope > np.maximum(2e-6, .035 * local_energy)) & audible
        hold = ((probability > threshold * .54) & (envelope > np.maximum(1e-6, .012 * local_energy))
                & audible)
        active = np.zeros(len(times), dtype=bool)
        # Hysteresis retains a quiet decay only after real note evidence starts.
        for lo, hi in _runs(hold):
            seeds = np.flatnonzero(seed[lo:hi])
            if len(seeds):
                active[lo + seeds[0]:hi] = True
        maximum_gap = .14 if role == "strings" else .08
        for lo, hi in list(_runs(~active)):
            if (lo > 0 and hi < len(active) and hi - lo <= round(maximum_gap / dt)
                    and audible[lo:hi].all()
                    and envelope[lo:hi].min() > .20 * min(envelope[lo - 1], envelope[hi])):
                active[lo:hi] = True
        for lo, hi in _runs(active):
            if (hi - lo) * dt < MIN_NOTE:
                continue
            peak_probability = float(evidence["note"][pitch, lo:hi].max())
            peak_onset = float(evidence["onset"][pitch, max(0, lo - 8):hi].max())
            peak_contour = float(evidence["contour"][pitch, lo:hi].max())
            if not (peak_probability > .35 or (peak_probability > .23 and peak_onset > .42)
                    or (peak_probability > .26 and peak_contour > .60)):
                continue
            median_probability = float(np.median(evidence["note"][pitch, lo:hi]))
            median_contour = float(np.median(evidence["contour"][pitch, lo:hi]))
            if (median_probability < .23
                    and not (peak_onset > .55 and median_contour > .45 and (hi - lo) * dt < .25)):
                continue
            if _harmonic_ghost(evidence, pitch, lo, hi):
                continue
            peak = float(envelope[lo:hi].max())
            left, right = lo, hi
            while (left > 0 and lo - left < round(.16 / dt) and envelope[left - 1] > .08 * peak
                   and probability[left - 1] > .10 and audible[left - 1]):
                left -= 1
            while (right < len(times) and right - hi < round(release / dt) and envelope[right] > .08 * peak
                   and probability[right] > .10 and audible[right]):
                right += 1
            cuts = _reattacks(evidence, pitch, left, right, role)
            right = _key_release(evidence, pitch, cuts[-1] if cuts else left, right, role)
            cuts = [cut for cut in cuts if cut < right]
            boundaries = [left] + cuts + [right]
            for index, (start, end) in enumerate(zip(boundaries, boundaries[1:])):
                start_seconds = max(0.0, float(times[start]) - .012)
                end_seconds = min(duration, float(times[end]) if end < len(times) else duration)
                if index < len(boundaries) - 2:
                    end_seconds = min(end_seconds, max(start_seconds, float(times[end]) - .020))
                if end_seconds - start_seconds < MIN_NOTE:
                    continue
                level = float(envelope[start:end].max())
                confidence = float(np.clip(np.median(evidence["note"][pitch, start:end]), 0, 1))
                if confidence < .20:
                    attack_end = min(end, start + round(.12 / dt))
                    attack_strength = float(evidence["onset"][pitch, max(0, start - 4):attack_end].max())
                    contour_strength = float(np.median(evidence["contour"][pitch, start:end]))
                    if end_seconds - start_seconds > .18 or attack_strength < .75 or contour_strength < .50:
                        continue
                notes.append({"start_seconds": round(start_seconds, 6),
                              "duration_seconds": round(end_seconds - start_seconds, 6),
                              "pitch": int(pitch + FIRST_PITCH),
                              "velocity": round(float(np.clip(.23 + 1.6 * np.sqrt(level), .10, .95)), 6),
                              "confidence": round(confidence, 6), "channels": [channel],
                              "reattack": index > 0})
    # Independently expanded releases can meet another region of the *same*
    # pitch. Merge these confidence fragments, never the deliberate reattacks
    # above (their previous key-off precedes the next key-on).
    consolidated = []
    for note in sorted(notes, key=lambda item: (item["pitch"], item["start_seconds"])):
        if (consolidated and consolidated[-1]["pitch"] == note["pitch"]
                and not note.get("reattack", False)
                and note["start_seconds"] < consolidated[-1]["start_seconds"] + consolidated[-1]["duration_seconds"]):
            previous = consolidated[-1]
            end = max(previous["start_seconds"] + previous["duration_seconds"],
                      note["start_seconds"] + note["duration_seconds"])
            previous["duration_seconds"] = round(end - previous["start_seconds"], 6)
            previous["velocity"] = max(previous["velocity"], note["velocity"])
            previous["confidence"] = max(previous["confidence"], note["confidence"])
        else:
            if (consolidated and consolidated[-1]["pitch"] == note["pitch"]
                    and note.get("reattack", False)
                    and consolidated[-1]["start_seconds"] + consolidated[-1]["duration_seconds"]
                    >= note["start_seconds"]):
                # A neighboring confidence region can expand its release over
                # this confirmed attack. Keep the attack and end the preceding
                # key first, rather than consolidating two breaths into one.
                previous = consolidated[-1]
                previous["duration_seconds"] = round(min(previous["duration_seconds"],
                    note["start_seconds"] - previous["start_seconds"] - .008), 6)
                if previous["duration_seconds"] < MIN_NOTE:
                    consolidated.pop()
            consolidated.append(note)
    return sorted(consolidated, key=lambda note: (note["start_seconds"], note["pitch"]))


def transcribe(audio, sample_rate, assets_dir, device, progress, check_cancel, work_dir, role="strings"):
    """Return source-relative, unsnapped notes with overlapping pitches intact."""
    audio = np.asarray(audio, dtype=np.float32)
    if audio.ndim != 2 or audio.shape[1] != 2 or not len(audio) or not np.isfinite(audio).all():
        raise ValueError("Sustained transcription needs finite stereo audio")
    if not 4000 <= sample_rate <= 384000 or len(audio) / sample_rate > 1800:
        raise ValueError("Sustained transcription supports at most 30 minutes at 4–384 kHz")
    if role not in ("strings", "flute", "vocal", "wind", "auto"):
        raise ValueError("Unknown sustained-source role")
    check_cancel()
    model_path = Path(assets_dir) / "basic-pitch.onnx"
    if not model_path.is_file() or _digest(model_path) != MODEL_SHA256:
        raise ValueError("Basic Pitch model is missing or failed SHA256 verification")
    session = _session(model_path)
    duration = len(audio) / sample_rate
    divisor = math.gcd(sample_rate, RATE)
    resampled = resample_poly(audio, RATE // divisor, sample_rate // divisor, axis=0).astype(np.float32)
    check_cancel()
    channels = [0] if np.array_equal(audio[:, 0], audio[:, 1]) else [0, 1]
    windows = math.ceil((len(resampled) + PAD) / MODEL_HOP)
    blocks = math.ceil(math.ceil(len(resampled) / STFT_HOP) / 512)
    raw_channels = {}
    for processed, channel in enumerate(channels):
        raw_channels[channel] = _infer_channel(resampled[:, channel], session, MODEL_SHA256, channel, Path(work_dir),
                                              check_cancel, progress, processed * windows, windows * len(channels))
    notes = []
    for processed, channel in enumerate(channels):
        raw = raw_channels.pop(channel)
        features = _acoustic_features(resampled[:, channel], check_cancel, progress,
                                      processed * blocks, blocks * len(channels))
        evidence = _align_evidence(raw, features)
        detected = _segment(evidence, duration, channel, role, check_cancel)
        if len(channels) == 1:
            for note in detected:
                note["channels"] = [0, 1]
        notes.extend(detected)
        _emit(progress, "analysis", 100 * (processed + 1) / len(channels),
              "Preserving independent pitches and repeated attacks")
    check_cancel()
    return {"notes": sorted(notes, key=lambda note: (note["start_seconds"], note["pitch"])),
            "pedal_events": [],
            "model": {"name": "Spotify Basic Pitch", "version": "0.4.0", "sha256": MODEL_SHA256,
                      "adapter_version": ADAPTER_VERSION, "decoder_parameters": dict(DECODER_PARAMETERS),
                      "provider": "CPUExecutionProvider", "channels_analyzed": channels,
                      "frame_hop_samples": FRAME_HOP, "window_hop_samples": MODEL_HOP,
                      "sample_rate": RATE, "timestamps": "actual_input_window_offsets"},
            "warnings": ["Sustained-source model runs on CPU; piano GPU selection does not change this backend.",
                         "Pitch evidence can retain leakage or miss weak notes; confidence is an uncalibrated model score."]}
