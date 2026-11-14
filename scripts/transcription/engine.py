"""Instrument-aware, phase-safe audio-to-MIDI jobs, shared by DAW and Colab."""
from __future__ import annotations

import argparse
from contextlib import redirect_stdout
import gc
import hashlib
import json
import math
import os
from pathlib import Path
import shutil
import subprocess
import sys
import threading
import uuid

from assets import ASSETS, AssetError, digest, directory_lock, verify_assets, verify_present

ENGINE_VERSION = "1.0.0"
SCHEMA_VERSION = 1
ROLES = ("piano", "strings", "flute", "vocal")
MAX_DURATION = 1800
MAX_NOTES = 100_000
_PROTOCOL_STREAM = sys.stdout
_PROTOCOL_LOCK = threading.Lock()


class TranscriptionError(RuntimeError):
    pass


class Cancelled(TranscriptionError):
    pass


def emit(event):
    with _PROTOCOL_LOCK:
        print(json.dumps(event, allow_nan=False), file=_PROTOCOL_STREAM, flush=True)


def check_cancelled(cancel_file):
    if cancel_file is not None and Path(cancel_file).exists():
        raise Cancelled("MIDI conversion cancelled; completed model windows remain available to resume.")


def atomic_json(path, value):
    path = Path(path)
    if path.is_symlink():
        raise TranscriptionError("A transcription artifact cannot be a symbolic link.")
    temporary = path.with_name(path.name + "." + uuid.uuid4().hex + ".partial")
    try:
        with temporary.open("x", encoding="utf-8") as output:
            json.dump(value, output, separators=(",", ":"), allow_nan=False)
            output.flush()
            os.fsync(output.fileno())
        temporary.replace(path)
    finally:
        temporary.unlink(missing_ok=True)


def read_audio(source, check_cancel):
    import numpy as np
    import soundfile as sf
    check_cancel()
    try:
        info = sf.info(source)
        if not 0 < info.duration <= MAX_DURATION or info.channels not in (1, 2):
            raise TranscriptionError("Choose finite mono or stereo audio of up to 30 minutes.")
        samples, sample_rate = sf.read(source, dtype="float32", always_2d=True)
    except TranscriptionError:
        raise
    except (RuntimeError, ValueError, sf.LibsndfileError):
        decoder = shutil.which("ffmpeg")
        if decoder is None:
            try:
                import imageio_ffmpeg
                decoder = imageio_ffmpeg.get_ffmpeg_exe()
            except (ImportError, RuntimeError) as error:
                raise TranscriptionError("This audio format requires the local FFmpeg runtime.") from error
        flags = subprocess.CREATE_NO_WINDOW if os.name == "nt" else 0
        decoded = subprocess.run([decoder, "-hide_banner", "-loglevel", "error", "-nostdin", "-i", str(source),
                                  "-map", "0:a:0", "-t", str(MAX_DURATION + 1), "-ac", "2", "-ar", "44100",
                                  "-f", "f32le", "pipe:1"], capture_output=True, check=False, creationflags=flags)
        if decoded.returncode or not decoded.stdout or len(decoded.stdout) % 8:
            raise TranscriptionError("Cannot decode the selected audio file.")
        samples = np.frombuffer(decoded.stdout, dtype="<f4").reshape(-1, 2).copy()
        sample_rate = 44100
    check_cancel()
    if not len(samples) or len(samples) / sample_rate > MAX_DURATION:
        raise TranscriptionError("Choose audio of up to 30 minutes.")
    for start in range(0, len(samples), 65536):
        check_cancel()
        if not np.isfinite(samples[start:start + 65536]).all():
            raise TranscriptionError("Input audio contains non-finite samples.")
    if samples.shape[1] == 1:
        samples = np.repeat(samples, 2, axis=1)
    return samples, int(sample_rate)


def merge_channel_notes(candidates, duration, role=None):
    """Fuse matching L/R evidence, preserve independent pitches and reattacks.

    Candidates from the same channel are never merged merely because their
    pitch is equal. Confidence selects the timing of the strongest matching
    onset; it is an evidence score, not a calibrated correctness probability.
    """
    notes = []
    for candidate in candidates:
        note = dict(candidate)
        pitch = note.get("pitch")
        if isinstance(pitch, bool) or not isinstance(pitch, int) or not 0 <= pitch <= 127:
            raise TranscriptionError("A model returned an invalid MIDI pitch.")
        for field in ("start_seconds", "duration_seconds", "velocity", "confidence"):
            value = note.get(field)
            if isinstance(value, bool) or not isinstance(value, (int, float)) or not math.isfinite(value):
                raise TranscriptionError(f"A model returned an invalid {field}.")
            note[field] = float(value)
        if not (0 < note["velocity"] <= 1 and 0 <= note["confidence"] <= 1):
            raise TranscriptionError("A model returned an invalid velocity or evidence score.")
        start = max(0.0, note["start_seconds"])
        end = min(duration, note["start_seconds"] + note["duration_seconds"])
        if end - start < 0.003:
            continue
        note["start_seconds"], note["duration_seconds"] = start, end - start
        channels = note.get("channels", [0, 1])
        if not isinstance(channels, list) or not channels or any(type(channel) is not int or channel not in (0, 1) for channel in channels):
            raise TranscriptionError("A model returned invalid channel evidence.")
        note["channels"] = sorted(set(channels))
        if "key_offset_seconds" in note:
            offset = note["key_offset_seconds"]
            if not isinstance(offset, (int, float)) or not math.isfinite(offset):
                raise TranscriptionError("A model returned an invalid key release time.")
            note["key_offset_seconds"] = max(start, min(end, float(offset)))
        notes.append(note)
    notes.sort(key=lambda note: (note["start_seconds"], note["pitch"]))
    groups = {pitch: [] for pitch in range(128)}
    for note in notes:
        matches = groups[note["pitch"]]
        prior = matches[-1] if matches else None
        same_start = prior is not None and abs(prior["start_seconds"] - note["start_seconds"]) < 1e-6
        different_channels = prior is not None and not set(prior["channels"]) & set(note["channels"])
        matching_attack = prior is not None and abs(prior["start_seconds"] - note["start_seconds"]) <= 0.035
        overlap = prior is not None and min(prior["start_seconds"] + prior["duration_seconds"],
                                           note["start_seconds"] + note["duration_seconds"]) > max(prior["start_seconds"], note["start_seconds"])
        slow_match = False
        fragment_match = False
        if role == "strings" and prior is not None:
            smaller = min(prior["duration_seconds"], note["duration_seconds"])
            shared = min(prior["start_seconds"] + prior["duration_seconds"],
                         note["start_seconds"] + note["duration_seconds"]) - max(prior["start_seconds"], note["start_seconds"])
            slow_match = (different_channels and smaller >= .3 and shared >= .75 * smaller
                          and abs(prior["start_seconds"] - note["start_seconds"]) <= .18
                          and not note.get("reattack", False))
            # One channel can lose model confidence during a continuous bow. It
            # is a fragment only when the opposite channel independently spans
            # nearly the whole fragment without a renewed acoustic attack.
            fragment_match = (smaller >= .3 and not note.get("reattack", False)
                              and any(not set(support["channels"]) & set(note["channels"])
                                      and not support.get("reattack", False)
                                      and min(support["end"], note["start_seconds"] + note["duration_seconds"])
                                      - max(support["start"], note["start_seconds"]) >= .85 * note["duration_seconds"]
                                      for support in prior.get("_support", [])))
        if same_start or different_channels and matching_attack and overlap or slow_match or fragment_match:
            combined_end = max(prior["start_seconds"] + prior["duration_seconds"],
                               note["start_seconds"] + note["duration_seconds"])
            combined_channels = sorted(set(prior["channels"]) | set(note["channels"]))
            support = prior.get("_support", []) + [{"start": note["start_seconds"],
                       "end": note["start_seconds"] + note["duration_seconds"],
                       "channels": note["channels"], "reattack": note.get("reattack", False)}]
            first_start = min(prior["start_seconds"], note["start_seconds"])
            if note["confidence"] > prior["confidence"]:
                matches[-1] = dict(note)
            if slow_match or fragment_match:
                matches[-1]["start_seconds"] = first_start
            matches[-1]["channels"] = combined_channels
            matches[-1]["duration_seconds"] = combined_end - matches[-1]["start_seconds"]
            matches[-1]["_support"] = support
        else:
            note["_support"] = [{"start": note["start_seconds"],
                                 "end": note["start_seconds"] + note["duration_seconds"],
                                 "channels": note["channels"], "reattack": note.get("reattack", False)}]
            matches.append(note)
    final = []
    for matches in groups.values():
        matches.sort(key=lambda note: note["start_seconds"])
        for index, note in enumerate(matches):
            if index + 1 < len(matches):
                gap = matches[index + 1]["start_seconds"] - note["start_seconds"]
                note["duration_seconds"] = min(note["duration_seconds"], gap - min(0.008, gap * 0.15))
            if note["duration_seconds"] >= 0.003:
                note.pop("_support", None)
                if "key_offset_seconds" in note:
                    note["key_offset_seconds"] = min(note["key_offset_seconds"], note["start_seconds"] + note["duration_seconds"])
                final.append(note)
    final.sort(key=lambda note: (note["start_seconds"], note["pitch"]))
    if len(final) > MAX_NOTES:
        raise TranscriptionError("The transcript exceeds the 100,000-note document limit.")
    return final


def normalize_pedals(pedals, duration):
    result = []
    for candidate in pedals:
        start, length = candidate.get("start_seconds"), candidate.get("duration_seconds")
        if isinstance(start, bool) or isinstance(length, bool) or not isinstance(start, (int, float)) or not isinstance(length, (int, float)) or not math.isfinite(start) or not math.isfinite(length):
            raise TranscriptionError("A model returned invalid pedal timing.")
        end = min(duration, start + length)
        start = max(0.0, start)
        if end > start:
            channels = candidate.get("channels", [0, 1])
            if not isinstance(channels, list) or not channels or any(type(channel) is not int or channel not in (0, 1) for channel in channels):
                raise TranscriptionError("A model returned invalid pedal channel evidence.")
            result.append({"start_seconds": start, "duration_seconds": end - start,
                           "channels": sorted(set(channels))})
    return sorted(result, key=lambda event: event["start_seconds"])


def write_midi(path, notes, pedals, role):
    import mido
    midi = mido.MidiFile(ticks_per_beat=960)
    track = mido.MidiTrack()
    midi.tracks.append(track)
    track.append(mido.MetaMessage("track_name", name=f"{role.title()} transcript", time=0))
    track.append(mido.MetaMessage("set_tempo", tempo=500_000, time=0))
    track.append(mido.Message("program_change", program={"piano": 0, "strings": 48, "flute": 73, "vocal": 53}[role], time=0))
    events = []
    ticks = lambda seconds: round(seconds * 1920)
    for note in notes:
        onset = ticks(note["start_seconds"])
        # Standard MIDI represents key release and pedal independently. The DAW
        # JSON instead retains estimated audible sustain because its note clips
        # do not currently store CC64.
        offset = ticks(note.get("key_offset_seconds", note["start_seconds"] + note["duration_seconds"]))
        events.extend([(onset, 2, mido.Message("note_on", note=note["pitch"], velocity=max(1, round(note["velocity"] * 127)))),
                       (max(onset + 1, offset), 1, mido.Message("note_off", note=note["pitch"], velocity=0))])
    # A stereo recording yields channel evidence, not two physical pedals. Union
    # pedal intervals so correlated L/R releases cannot prematurely lift sustain.
    pedal_edges = sorted([(ticks(event["start_seconds"]), 1) for event in pedals]
                         + [(ticks(event["start_seconds"] + event["duration_seconds"]), -1) for event in pedals])
    held = 0
    for tick, change in pedal_edges:
        previous = held
        held += change
        if bool(previous) != bool(held):
            events.append((tick, 0, mido.Message("control_change", control=64, value=127 if held else 0)))
    previous_tick = 0
    for tick, _, message in sorted(events, key=lambda event: (event[0], event[1])):
        message.time = tick - previous_tick
        track.append(message)
        previous_tick = tick
    track.append(mido.MetaMessage("end_of_track", time=0))
    path = Path(path)
    temporary = path.with_name(path.name + "." + uuid.uuid4().hex + ".partial")
    try:
        midi.save(str(temporary))
        temporary.replace(path)
    finally:
        temporary.unlink(missing_ok=True)


def transcribe(input_path, output_dir, assets_dir, role, device="auto", progress=emit,
               cancel_file=None, predictor_factory=None):
    if role not in ROLES or device not in ("auto", "cpu", "cuda"):
        raise TranscriptionError("Choose piano, strings, flute or vocal and an available device.")
    source = Path(input_path).resolve(strict=True)
    output = Path(output_dir).resolve()
    assets_dir = Path(assets_dir).resolve()
    if source == output or output in source.parents:
        raise TranscriptionError("A result folder cannot contain the input recording.")
    def check():
        check_cancelled(cancel_file)
    def report(event):
        check()
        event = dict(event)
        event["type"] = "progress"
        percent = event.get("percent", 0)
        if not isinstance(percent, (int, float)) or not math.isfinite(percent):
            raise TranscriptionError("Invalid model progress event.")
        event["percent"] = min(100.0, max(0.0, float(percent)))
        progress(event)
    check()
    with directory_lock(output):
        owner = output / "job-owner.json"
        if owner.exists():
            if owner.is_symlink() or owner.stat().st_size > 4096 or json.loads(owner.read_text()).get("owner") != "noctave-midi-transcription":
                raise TranscriptionError("The result folder belongs to another job or application.")
        else:
            if any(path.name != ".lock" for path in output.iterdir()):
                raise TranscriptionError("Choose an empty result folder for this MIDI job.")
            atomic_json(owner, {"owner": "noctave-midi-transcription", "schema_version": 1})
        report({"phase": "decoding", "percent": 0, "message": "Reading the complete stereo input"})
        source_hash = digest(source, check)
        audio, rate = read_audio(source, check)
        if digest(source, check) != source_hash:
            raise TranscriptionError("Input audio changed while being read; start a fresh job.")
        duration = len(audio) / rate
        report({"phase": "decoding", "percent": 100, "message": "Stereo timing and input hash verified"})
        if predictor_factory is None:
            verify_assets(assets_dir, report, check)
        import numpy as np
        environment = {"numpy": np.__version__}
        if predictor_factory is None:
            if role == "piano":
                import torch
                environment["torch"] = torch.__version__
                environment["cuda_available"] = torch.cuda.is_available()
            else:
                import onnxruntime
                environment["onnxruntime"] = onnxruntime.__version__
        provenance = {"engine_version": ENGINE_VERSION, "role": role, "device": device,
                      "input_sha256": source_hash, "sample_rate": rate, "frames": len(audio),
                      "models": {name: asset["sha256"] for name, asset in ASSETS.items()},
                      "environment": environment}
        if predictor_factory is None:
            provenance["code_sha256"] = {name: digest(Path(__file__).parent / name, check)
                                         for name in ("engine.py", "assets.py", "piano.py", "sustained.py", "vocal.py")}
        provenance_path = output / "provenance.json"
        if provenance_path.exists() and json.loads(provenance_path.read_text()) != provenance:
            raise TranscriptionError("Input, role, model or runtime changed; choose a new job folder.")
        atomic_json(provenance_path, provenance)
        work = output / "windows"
        if work.is_symlink():
            raise TranscriptionError("Invalid model-window folder.")
        work.mkdir(exist_ok=True)
        report({"phase": "loading", "percent": 0, "message": f"Loading the {role} transcription model"})
        if predictor_factory is not None:
            predict = predictor_factory
        elif role == "piano":
            from piano import transcribe as predict
        elif role == "vocal":
            from vocal import transcribe as predict
        else:
            from sustained import transcribe as sustained_transcribe
            predict = lambda *args: sustained_transcribe(*args, role=role)
        with redirect_stdout(sys.stderr):
            result = predict(audio, rate, assets_dir, device, report, check, work)
        check()
        report({"phase": "saving", "percent": 0, "message": "Combining stereo note evidence and preserving repeated attacks"})
        notes = merge_channel_notes(result["notes"], duration, role)
        pedals = normalize_pedals(result.get("pedal_events", []), duration)
        warnings = [str(warning) for warning in result.get("warnings", [])]
        warnings.append("Evidence scores describe model support; they are not calibrated probabilities of musical correctness.")
        if not notes:
            warnings.append("No supported notes were detected. Review the instrument profile and input before adding MIDI.")
        edges = sorted([(note["start_seconds"], 1) for note in notes]
                       + [(note["start_seconds"] + note["duration_seconds"], -1) for note in notes])
        count = maximum = 0
        for _, change in edges:
            count += change
            maximum = max(maximum, count)
        document = {"schema_version": SCHEMA_VERSION, "engine_version": ENGINE_VERSION,
                    "role": role, "duration_seconds": duration,
                    "source": {"sha256": source_hash, "file_name": source.name},
                    "notes": notes, "pedal_events": pedals, "warnings": warnings,
                    "model": result.get("model", {}), "midi_file": "transcript.mid",
                    "statistics": {"note_count": len(notes), "maximum_simultaneous_notes": maximum,
                                   "pitch_range": [min(note["pitch"] for note in notes), max(note["pitch"] for note in notes)] if notes else [],
                                   "stereo_candidates": len(result["notes"]), "merged_stereo_candidates": len(result["notes"]) - len(notes)}}
        manifest = output / "manifest.json"
        check()
        midi_path = output / "transcript.mid"
        if midi_path.is_symlink():
            raise TranscriptionError("Invalid MIDI destination.")
        write_midi(midi_path, notes, pedals, role)
        document["midi_sha256"] = digest(midi_path, check)
        atomic_json(manifest, document)
        gc.collect()
        report({"phase": "complete", "percent": 100, "message": f"{len(notes)} notes ready for review"})
        return manifest


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--input", type=Path)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--assets-dir", type=Path, required=True)
    parser.add_argument("--role", choices=ROLES, default="piano")
    parser.add_argument("--device", choices=("auto", "cpu", "cuda"), default="auto")
    parser.add_argument("--cancel-file", type=Path)
    parser.add_argument("--prepare-assets", action="store_true")
    args = parser.parse_args(argv)
    try:
        if args.prepare_assets:
            verify_assets(args.assets_dir, lambda event: emit({"type": "progress", **event}),
                          lambda: check_cancelled(args.cancel_file))
            return 0
        if args.input is None or args.output is None:
            raise TranscriptionError("Choose an input recording and result folder.")
        manifest = transcribe(args.input, args.output, args.assets_dir, args.role, args.device,
                              cancel_file=args.cancel_file)
        emit({"type": "complete", "manifest": str(manifest)})
        return 0
    except (Cancelled, KeyboardInterrupt) as error:
        emit({"type": "cancelled", "message": str(error) or "MIDI conversion cancelled; completed windows can be resumed."})
        return 2
    except Exception as error:
        emit({"type": "error", "message": str(error), "error_class": type(error).__name__})
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
