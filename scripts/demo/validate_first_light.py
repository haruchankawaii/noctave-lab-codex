"""Read-only round-trip check of a generated First Light score directory.

Requires mido. Usage: python validate_first_light.py path/to/score-directory
The JSON receipt is printed to standard output; input files are never changed.
"""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import sys

import mido

PPQ = 960


def require(condition: bool, message: str) -> None:
    if not condition:
        raise ValueError(message)


def read_notes(track: mido.MidiTrack, total_ticks: int) -> tuple[list, int]:
    tick = 0
    active = {}
    notes = []
    peak = 0
    for message in track:
        tick += message.time
        if message.type not in ("note_on", "note_off"):
            continue
        key = (message.channel, message.note)
        if message.type == "note_on" and message.velocity > 0:
            require(key not in active, f"Duplicate active note {key} at tick {tick}")
            active[key] = (tick, message.velocity)
            peak = max(peak, len(active))
        else:
            require(key in active, f"Unmatched note off {key} at tick {tick}")
            start, velocity = active.pop(key)
            require(tick > start, f"Non-positive note duration for {key}")
            notes.append((start, tick - start, message.note, velocity))
    require(not active, f"Hanging notes: {active}")
    require(tick == total_ticks, "MIDI part does not end at the common score endpoint")
    return sorted(notes), peak


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def validate_score(directory: Path) -> dict:
    root = directory.expanduser().resolve()
    score_path = root / "score.json"
    score = json.loads(score_path.read_text(encoding="utf-8"))
    require(score["schema"] == "noctave.original_orchestral_score/1", "Unsupported score schema")
    parts = score["tracks"]
    total_ticks = score["duration_beats"] * PPQ
    combined_path = root / "First-Light-orchestra.mid"
    combined = mido.MidiFile(combined_path)
    require(combined.type == 1 and combined.ticks_per_beat == PPQ, "Expected type-1 MIDI at 960 PPQ")
    require(len(parts) == 7 and len(combined.tracks) == len(parts) + 1, "Expected seven parts and one conductor track")
    require(abs(combined.length - score["duration_seconds"]) < .001, "MIDI tempo/duration differs from score")
    receipts = []
    for index, part in enumerate(parts):
        expected = sorted((
            round(n["start_beat"] * PPQ),
            round((n["start_beat"] + n["duration_beats"]) * PPQ) - round(n["start_beat"] * PPQ),
            n["midi"], n["velocity"],
        ) for n in part["notes"])
        require(bool(expected), f"Empty part: {part['id']}")
        require(all(0 <= n[2] <= 127 and 1 <= n[3] <= 127 and n[1] > 0 for n in expected), f"Invalid note in {part['id']}")
        notes, polyphony = read_notes(combined.tracks[index + 1], total_ticks)
        require(notes == expected, f"Combined MIDI differs from score: {part['id']}")
        filename = f"{index + 1:02d}-{part['id']}.mid"
        require(Path(filename).name == filename, "Part filename must stay inside the score directory")
        individual_path = root / filename
        individual = mido.MidiFile(individual_path)
        require(individual.type == 1 and individual.ticks_per_beat == PPQ and len(individual.tracks) == 2, f"Invalid individual MIDI structure: {part['id']}")
        require(abs(individual.length - score["duration_seconds"]) < .001, f"Individual MIDI tempo/duration differs: {part['id']}")
        individual_notes, individual_polyphony = read_notes(individual.tracks[1], total_ticks)
        require(individual_notes == expected and individual_polyphony == polyphony, f"Individual MIDI differs from score: {part['id']}")
        receipts.append({
            "id": part["id"], "notes": len(notes), "peak_polyphony": polyphony,
            "velocity_range": [min(n[3] for n in notes), max(n[3] for n in notes)],
            "individual_midi_sha256": sha256(individual_path),
        })
    return {
        "result": "passed", "combined_midi_duration_seconds": combined.length,
        "combined_midi_sha256": sha256(combined_path), "score_sha256": sha256(score_path),
        "total_note_ons": sum(t["notes"] for t in receipts),
        "checks": [
            "All seven individual MIDI files and combined MIDI match every score pitch, timing and velocity",
            "All notes have matching note-offs, positive durations and no overlapping repeated pitches",
            "The common 32-bar endpoint and tempo survive MIDI round trip",
        ],
        "parts": receipts,
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("score_dir", type=Path, help="Existing directory containing score.json and the eight MIDI files")
    args = parser.parse_args(argv)
    try:
        receipt = validate_score(args.score_dir)
    except (OSError, ValueError, KeyError, TypeError, EOFError) as error:
        parser.error(str(error))
    if hasattr(sys.stdout, "reconfigure"):
        sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    print(json.dumps(receipt, indent=2, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
