"""Verified 88-key piano inference without stereo phase cancellation.

The publisher model estimates each channel independently. Channel candidates
remain annotated for the shared engine to merge; no harmonic/octave rule or
polyphony limit removes a simultaneous key. Completed model windows are retained
so a cancelled operation does not have to repeat inference.
"""
from __future__ import annotations

from contextlib import redirect_stdout
import hashlib
import json
import math
from pathlib import Path
import os
import sys

import numpy as np

CHECKPOINT = "CRNN_note_F1=0.9677_pedal_F1=0.9186.pth"
CHECKPOINT_SIZE = 171966578
CHECKPOINT_SHA256 = "c3fa9730725bf4a762f1c14bc80cd5986eacda01b026f5a4a2525cd607876141"
MODEL_RATE = 16000
FPS = 100
WINDOW_SAMPLES = 10 * MODEL_RATE
STRIDE_SAMPLES = 5 * MODEL_RATE
ONSET_THRESHOLD = 0.30
FRAME_THRESHOLD = 0.10
ADAPTER_VERSION = "1.0.2"
# Decoder-only changes do not invalidate identical verified neural windows.
INFERENCE_VERSION = "1.0.0"
WEAK_KEY_ONSET_THRESHOLD = 0.45
WEAK_KEY_SUPPORT_SECONDS = 0.05
ONSET_ACQUISITION_SECONDS = 0.04
ONSET_ACQUISITION_SUPPORT_SECONDS = 0.05
OUTPUT_DIMS = {
    "reg_onset_output": 88, "reg_offset_output": 88,
    "frame_output": 88, "velocity_output": 88,
    "reg_pedal_onset_output": 1, "reg_pedal_offset_output": 1,
    "pedal_frame_output": 1,
}


def _progress(callback, phase, percent, message, **extra):
    callback({"type": "progress", "phase": phase,
              "percent": float(max(0, min(100, percent))), "message": message, **extra})


def _hash(path, check_cancel):
    result = hashlib.sha256()
    with Path(path).open("rb") as handle:
        while block := handle.read(1024 * 1024):
            check_cancel()
            result.update(block)
    return result.hexdigest()


def _safe_file(directory, name):
    path = directory / name
    if path.is_symlink() or not path.resolve().is_relative_to(directory):
        raise ValueError("Unsafe piano checkpoint/cache path.")
    return path


def _verify_checkpoint(assets_dir, check_cancel):
    directory = Path(assets_dir).resolve()
    checkpoint = _safe_file(directory, CHECKPOINT)
    if not checkpoint.is_file() or checkpoint.stat().st_size != CHECKPOINT_SIZE:
        raise ValueError("The verified piano checkpoint is missing or incomplete. Run transcription setup.")
    if _hash(checkpoint, check_cancel) != CHECKPOINT_SHA256:
        raise ValueError("Piano model checksum does not match the publisher checkpoint.")
    return checkpoint


def _runtime_info(device):
    import torch
    if device == "auto":
        device = "cuda" if torch.cuda.is_available() else "cpu"
    if device not in ("cpu", "cuda"):
        raise ValueError("Piano device must be auto, cpu or cuda.")
    if device == "cuda" and not torch.cuda.is_available():
        raise ValueError("CUDA is unavailable in this runtime. Choose CPU or a GPU runtime.")
    return device, torch.__version__


def _load_model(checkpoint, device):
    import torch
    from piano_transcription_inference.models import Note_pedal

    torch.set_num_threads(2)
    device, version = _runtime_info(device)
    # Only tensor/state dictionaries from the checksum-verified publisher file
    # are loaded. The upstream convenience class also downloads weights and
    # accepts incomplete state dictionaries; neither behavior is used here.
    with redirect_stdout(sys.stderr):
        weights = torch.load(checkpoint, map_location="cpu", weights_only=True)
        if set(weights) != {"model"} or set(weights["model"]) != {"note_model", "pedal_model"}:
            raise ValueError("Unexpected piano checkpoint state dictionary.")
        model = Note_pedal(frames_per_second=FPS, classes_num=88)
        model.load_state_dict(weights["model"], strict=True)
        model.to(device)
        model.eval()
    return model, device, version


def _predict(model, samples, device):
    import torch
    with torch.inference_mode():
        result = model(torch.from_numpy(samples[None, :]).to(device))
    return {key: value.detach().cpu().numpy()[0].astype(np.float32, copy=False)
            for key, value in result.items()}


def _validate_arrays(arrays, window=True):
    if set(arrays) != set(OUTPUT_DIMS):
        raise ValueError("Unexpected piano model output names.")
    frames = next(iter(arrays.values())).shape[0]
    if window and frames != 1001:
        raise ValueError("Unexpected piano model output length.")
    for key, dim in OUTPUT_DIMS.items():
        value = arrays[key]
        if value.dtype != np.float32 or value.shape != (frames, dim):
            raise ValueError("Unexpected piano model output dimensions or dtype.")
        if not np.isfinite(value).all() or np.any(value < 0) or np.any(value > 1):
            raise ValueError("Invalid piano model output probability.")


def _cached_window(path, provenance, check_cancel):
    metadata = _safe_file(path.parent, path.name + ".json")
    if not path.exists() or not metadata.exists():
        return None
    if metadata.stat().st_size > 4096 or path.stat().st_size > 8 * 1024 * 1024:
        return None
    try:
        doc = json.loads(metadata.read_text(encoding="utf-8"))
        if doc.get("provenance") != provenance or doc.get("sha256") != _hash(path, check_cancel):
            return None
        with np.load(path, allow_pickle=False) as archive:
            arrays = {key: archive[key] for key in archive.files}
        _validate_arrays(arrays)
        return arrays
    except (OSError, ValueError, KeyError):
        return None


def _save_window(path, arrays, provenance, check_cancel):
    _validate_arrays(arrays)
    temporary = _safe_file(path.parent, path.name + ".partial")
    metadata = _safe_file(path.parent, path.name + ".json")
    metadata_temporary = _safe_file(path.parent, metadata.name + ".partial")
    try:
        with temporary.open("wb") as handle:
            np.savez_compressed(handle, **arrays)
            handle.flush()
            os.fsync(handle.fileno())
        check_cancel()
        digest = _hash(temporary, check_cancel)
        temporary.replace(path)
        with metadata_temporary.open("w", encoding="utf-8", newline="\n") as handle:
            json.dump({"provenance": provenance, "sha256": digest}, handle, allow_nan=False)
            handle.flush()
            os.fsync(handle.fileno())
        metadata_temporary.replace(metadata)
    finally:
        temporary.unlink(missing_ok=True)
        metadata_temporary.unlink(missing_ok=True)


def _deframe(windows, duration):
    """Use the publisher's interior 5 seconds at each overlapping boundary."""
    result = {}
    count = len(windows)
    frames = math.ceil(duration * FPS) + 1
    for key in OUTPUT_DIMS:
        if count == 1:
            value = windows[0][key]
        else:
            sections = [windows[0][key][:750]]
            sections.extend(window[key][250:750] for window in windows[1:-1])
            sections.append(windows[-1][key][250:1000])
            value = np.concatenate(sections)
        result[key] = np.ascontiguousarray(value[:frames], dtype=np.float32)
    _validate_arrays(result, window=False)
    return result


def _onset_acquisition_frames(arrays):
    """Permit bounded frame activation lag after an independently learned onset.

    The publisher VAD otherwise ends a key at its first inactive frame, even
    when that frame immediately follows the onset. Only a sustained run from
    this same pitch can establish acquisition, before the next learned attack.
    This temporary view is never used for confidence or written to a cache.
    """
    original = arrays["frame_output"]
    acquired = original.copy()
    grace = math.ceil(ONSET_ACQUISITION_SECONDS * FPS)
    support = math.ceil(ONSET_ACQUISITION_SUPPORT_SECONDS * FPS)
    bridge = np.nextafter(np.float32(FRAME_THRESHOLD), np.float32(np.inf))
    for pitch in range(original.shape[1]):
        # Match the publisher's monotonic two-neighbor onset peak criterion.
        # Zero padding also preserves its guarded source-boundary behavior.
        value = np.pad(arrays["reg_onset_output"][:, pitch], (2, 2))
        peaks = np.flatnonzero(
            (value[2:-2] > ONSET_THRESHOLD)
            & (value[2:-2] >= value[1:-3]) & (value[1:-3] >= value[:-4])
            & (value[2:-2] >= value[3:-1]) & (value[3:-1] >= value[4:]))
        for ordinal, onset in enumerate(peaks):
            onset = int(onset)
            if onset + 1 >= len(original) or original[onset + 1, pitch] > FRAME_THRESHOLD:
                continue
            following = int(peaks[ordinal + 1]) if ordinal + 1 < len(peaks) else len(original)
            latest = min(onset + grace, following - support)
            for start in range(onset + 1, latest + 1):
                if np.all(original[start:start + support, pitch] > FRAME_THRESHOLD):
                    acquired[onset + 1:start, pitch] = np.maximum(
                        original[onset + 1:start, pitch], bridge)
                    break
    return acquired


def _postprocess(arrays):
    from piano_transcription_inference.utilities import RegressionPostProcessor
    # Guard frames let the upstream peak detector see onsets at frame zero and
    # avoid its truthiness check dropping a note whose onset index is zero.
    padding = 5
    prepared = dict(arrays, frame_output=_onset_acquisition_frames(arrays))
    guarded = {key: np.pad(value, ((padding, padding), (0, 0))) for key, value in prepared.items()}
    processor = RegressionPostProcessor(FPS, 88, ONSET_THRESHOLD, 0.30, FRAME_THRESHOLD, 0.20)
    events, pedals = processor.output_dict_to_midi_events(guarded)
    shift = padding / FPS
    return ([{**event, "onset_time": float(event["onset_time"]) - shift,
              "offset_time": float(event["offset_time"]) - shift} for event in events],
            [{"onset_time": float(event["onset_time"]) - shift,
              "offset_time": float(event["offset_time"]) - shift} for event in pedals or []])


def _decode_output(arrays, duration, channels):
    events, pedals = _postprocess(arrays)
    pedal_events = []
    for event in pedals:
        start = max(0.0, event["onset_time"])
        end = min(duration, event["offset_time"])
        if end <= start:
            continue
        j, k = max(0, int(start * FPS)), min(len(arrays["pedal_frame_output"]), math.ceil(end * FPS) + 1)
        confidence = float(np.mean(arrays["pedal_frame_output"][j:k, 0]))
        pedal_events.append({"start_seconds": start, "duration_seconds": end - start,
                             "confidence": confidence, "channels": list(channels)})
    notes = []
    for event in events:
        start = max(0.0, event["onset_time"])
        end = min(duration, event["offset_time"])
        pitch = int(event["midi_note"])
        if start >= duration or end - start < 0.02 or not 21 <= pitch <= 108:
            continue
        j = max(0, round(start * FPS))
        k = min(len(arrays["frame_output"]), math.ceil(end * FPS) + 1)
        near = slice(max(0, j - 3), min(len(arrays["frame_output"]), j + 4))
        onset = float(np.max(arrays["reg_onset_output"][near, pitch - 21]))
        frame = float(np.max(arrays["frame_output"][j:k, pitch - 21]))
        # Pitch-specific learned attack and key activity both contribute. A
        # weak fundamental or another note's harmonic is never a veto.
        if onset < ONSET_THRESHOLD or frame < 0.08:
            continue
        if frame < 0.18 and onset < 0.65:
            # A quiet simultaneous key can have a confident learned attack but
            # much weaker frame support than the bass. Require sustained support
            # from THIS pitch instead of rejecting every such event outright.
            # Isolated frame spikes and vague weak attacks remain rejected.
            active = arrays["frame_output"][j:k, pitch - 21] >= FRAME_THRESHOLD
            changes = np.diff(np.pad(active.astype(np.int8), (1, 1)))
            lengths = np.flatnonzero(changes == -1) - np.flatnonzero(changes == 1)
            sustained = len(lengths) and int(lengths.max()) >= math.ceil(WEAK_KEY_SUPPORT_SECONDS * FPS)
            if onset < WEAK_KEY_ONSET_THRESHOLD or not sustained:
                continue
        velocity = float(np.clip(event["velocity"] / 127, 1 / 127, 1))
        notes.append({"start_seconds": start, "duration_seconds": end - start,
                      "pitch": pitch, "velocity": velocity,
                      "confidence": min(1.0, 0.7 * onset + 0.3 * frame),
                      "channels": list(channels), "key_offset_seconds": end})
    notes.sort(key=lambda event: (event["start_seconds"], event["pitch"]))
    next_onsets = {}
    for note in reversed(notes):
        start = note["start_seconds"]
        end = note["key_offset_seconds"]
        for pedal in pedal_events:
            release = pedal["start_seconds"] + pedal["duration_seconds"]
            if pedal["start_seconds"] <= end < release:
                end = release
        next_onset = next_onsets.get(note["pitch"])
        if next_onset is not None:
            end = min(end, max(start + 0.001, next_onset - 0.005))
        note["duration_seconds"] = min(duration, end) - start
        next_onsets[note["pitch"]] = start
    return notes, pedal_events


def transcribe(audio, sample_rate, assets_dir, device, progress, check_cancel, work_dir):
    """Transcribe float32 [frames, 2]; return channel-annotated note candidates."""
    from scipy.signal import resample_poly

    if not isinstance(audio, np.ndarray) or audio.dtype != np.float32 or audio.ndim != 2 or audio.shape[1] != 2:
        raise ValueError("Piano input must be float32 stereo [frames, 2].")
    if not len(audio) or not np.isfinite(audio).all() or not isinstance(sample_rate, int) or sample_rate <= 0:
        raise ValueError("Piano input samples and sample rate must be valid.")
    directory = Path(work_dir).resolve()
    directory.mkdir(parents=True, exist_ok=True)
    check_cancel()
    _progress(progress, "loading", 0, "Checking the 88-key piano model")
    checkpoint = _verify_checkpoint(assets_dir, check_cancel)
    duration = len(audio) / sample_rate
    common = math.gcd(sample_rate, MODEL_RATE)
    samples = np.ascontiguousarray(resample_poly(audio, MODEL_RATE // common, sample_rate // common, axis=0), dtype=np.float32)
    identical = np.array_equal(audio[:, 0], audio[:, 1])
    channels = [(0, [0, 1])] if identical else [(0, [0]), (1, [1])]
    padded_length = math.ceil(len(samples) / WINDOW_SAMPLES) * WINDOW_SAMPLES
    starts = range(0, padded_length - WINDOW_SAMPLES + 1, STRIDE_SAMPLES)
    total = len(starts) * len(channels)
    completed = reused = 0
    notes, pedals = [], []
    model = None
    actual_device, torch_version = _runtime_info(device)
    for channel, annotations in channels:
        windows = []
        for start in starts:
            check_cancel()
            window = samples[start:start + WINDOW_SAMPLES, channel]
            if len(window) < WINDOW_SAMPLES:
                window = np.pad(window, (0, WINDOW_SAMPLES - len(window)))
            window = np.ascontiguousarray(window, dtype=np.float32)
            provenance = {"adapter_version": INFERENCE_VERSION, "model_sha256": CHECKPOINT_SHA256,
                          "input_sha256": hashlib.sha256(window.tobytes()).hexdigest(),
                          "channel": channel, "start_sample": start,
                          "device": actual_device, "torch_version": torch_version}
            path = _safe_file(directory, f"piano-channel-{channel}-window-{start:09}.npz")
            arrays = _cached_window(path, provenance, check_cancel)
            if arrays is None:
                if model is None:
                    _progress(progress, "loading", 50, "Loading piano onset, key and pedal models")
                    check_cancel()
                    model, actual_device, torch_version = _load_model(checkpoint, actual_device)
                arrays = _predict(model, window, actual_device)
                check_cancel()
                _save_window(path, arrays, provenance, check_cancel)
            else:
                reused += 1
            windows.append(arrays)
            completed += 1
            _progress(progress, "inference", 100 * completed / total,
                      f"Piano channel {channel + 1}: window {completed} of {total}",
                      completed_windows=completed, total_windows=total, reused_windows=reused)
        check_cancel()
        arrays = _deframe(windows, duration)
        channel_notes, channel_pedals = _decode_output(arrays, duration, annotations)
        notes.extend(channel_notes)
        pedals.extend(channel_pedals)
    _progress(progress, "analysis", 100, "Decoded independent piano keys, attacks and sustain")
    notes.sort(key=lambda event: (event["start_seconds"], event["pitch"], event["channels"]))
    pedals.sort(key=lambda event: (event["start_seconds"], event["channels"]))
    return {"notes": notes, "pedal_events": pedals,
            "model": {"name": "Kong high-resolution piano note/pedal CRNN", "version": "0.0.6",
                      "checkpoint_sha256": CHECKPOINT_SHA256, "checkpoint_bytes": CHECKPOINT_SIZE,
                      "publisher": "https://github.com/qiuqiangkong/piano_transcription_inference",
                      "sample_rate": MODEL_RATE, "frames_per_second": FPS, "key_range": [21, 108],
                      "onset_threshold": ONSET_THRESHOLD, "frame_threshold": FRAME_THRESHOLD,
                      "adapter_version": ADAPTER_VERSION,
                      "weak_key_onset_threshold": WEAK_KEY_ONSET_THRESHOLD,
                      "weak_key_support_seconds": WEAK_KEY_SUPPORT_SECONDS,
                      "onset_acquisition_seconds": ONSET_ACQUISITION_SECONDS,
                      "onset_acquisition_support_seconds": ONSET_ACQUISITION_SUPPORT_SECONDS,
                      "stereo_method": "identical channels inferred once" if identical else "independent left/right inference",
                      "device": actual_device, "torch_version": torch_version,
                      "completed_windows": completed, "reused_windows": reused},
            "warnings": ["Piano key releases and sustain pedal are model estimates; review reverberant or overlapping material."]}
