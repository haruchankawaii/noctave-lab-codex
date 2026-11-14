"""Write the original First Light orchestral score to a NEW output directory.

Requires Python 3.10+ and mido. No audio, models, plugins or source songs are read.
Usage: python compose_first_light.py path/to/a/new-score-directory
Existing output directories are rejected, including empty directories.
"""
from __future__ import annotations

import argparse
from io import BytesIO
import json
import sys
import math
from pathlib import Path

import mido

BPM = 112
PPQ = 960
BEAT_SECONDS = 60 / BPM
BARS = 32


def pitch(name: str) -> int:
    pc = {"C": 0, "D": 2, "E": 4, "F": 5, "G": 7, "A": 9, "B": 11}[name[0]]
    i = 1
    if name[i:i + 1] in ("#", "b"):
        pc += 1 if name[i] == "#" else -1
        i += 1
    return 12 * (int(name[i:]) + 1) + pc


def compose_score() -> dict:
    SECTIONS = [
        {"name": "I · First light", "bars": [1, 8], "dynamic": "mp", "character": "A quiet question; D–F–E–D introduces the main motif."},
        {"name": "II · Answering winds", "bars": [9, 16], "dynamic": "mf", "character": "Flute answers the strings; the motif reaches the upper register before a soft cadence."},
        {"name": "III · Gathering", "bars": [17, 24], "dynamic": "crescendo mf–f", "character": "More active inner voices and rising bass tension prepare the dominant."},
        {"name": "IV · Open sky", "bars": [25, 32], "dynamic": "f, then diminuendo to mp", "character": "D6 is the melodic summit; A7(b9) resolves to a sustained D-minor colour."},
    ]
    for section in SECTIONS:
        section["start_beat"] = (section["bars"][0] - 1) * 4
        section["end_beat"] = section["bars"][1] * 4

    # Bass notes are explicit inversion choices, rather than mechanically matching the chord root.
    HARMONY = [
        ("Dm(add9)", "D2", ["D3", "A3", "F3", "E4"], ["F4", "A4"], ["D3", "A3"]),
        ("Bbmaj7", "Bb2", ["Bb2", "F3", "A3", "D4"], ["D4", "A4"], ["Bb2", "F3"]),
        ("F/A", "A2", ["A2", "C3", "F3", "A3"], ["C4", "A4"], ["C3", "F3"]),
        ("Csus4 → C", "C3", ["C3", "G3", "E3", "G3"], ["C4", "G4"], ["C3", "G3"]),
        ("Gm(add9)", "G2", ["G2", "D3", "Bb3", "A3"], ["D4", "A4"], ["G3", "Bb3"]),
        ("Dm/F", "F2", ["F3", "A3", "D3", "A3"], ["D4", "A4"], ["D3", "F3"]),
        ("Bb6", "Bb2", ["Bb2", "F3", "G3", "D4"], ["D4", "G4"], ["Bb2", "F3"]),
        ("A7sus4 → A7", "A2", ["A2", "E3", "G3", "C#4"], ["C#4", "G4"], ["A2", "E3"]),
        ("Dm(add9)", "D2", ["D3", "A3", "F3", "E4"], ["F4", "A4"], ["D3", "A3"]),
        ("C/E", "E2", ["E3", "G3", "C4", "G3"], ["E4", "G4"], ["C3", "G3"]),
        ("Fmaj7", "F2", ["F3", "C4", "A3", "E4"], ["E4", "A4"], ["C3", "F3"]),
        ("Bbmaj7", "Bb2", ["Bb2", "F3", "A3", "D4"], ["D4", "A4"], ["Bb2", "F3"]),
        ("Gm9", "G2", ["G2", "D3", "Bb3", "F3"], ["F4", "A4"], ["G3", "Bb3"]),
        ("Dm/A", "A2", ["A2", "D3", "F3", "A3"], ["D4", "F4"], ["D3", "A3"]),
        ("A7", "A2", ["A2", "E3", "G3", "C#4"], ["C#4", "G4"], ["A2", "E3"]),
        ("Dm(add9)", "D2", ["D3", "A3", "F3", "E4"], ["F4", "A4"], ["D3", "A3"]),
        ("Bbmaj7", "Bb2", ["Bb2", "F3", "A3", "D4"], ["D4", "A4"], ["Bb2", "F3"]),
        ("C(add9)", "C3", ["C3", "G3", "D4", "E3"], ["D4", "G4"], ["C3", "G3"]),
        ("Dm9", "D2", ["D3", "A3", "F3", "E4"], ["C4", "F4"], ["D3", "A3"]),
        ("F/A", "A2", ["A2", "C3", "F3", "A3"], ["C4", "A4"], ["C3", "F3"]),
        ("Bbmaj7", "Bb2", ["Bb2", "F3", "A3", "D4"], ["D4", "A4"], ["Bb2", "F3"]),
        ("Gm9", "G2", ["G2", "D3", "Bb3", "F3"], ["F4", "A4"], ["G3", "Bb3"]),
        ("A7sus4", "A2", ["A2", "E3", "G3", "D4"], ["D4", "G4"], ["A2", "E3"]),
        ("A7", "A2", ["A2", "E3", "G3", "C#4"], ["C#4", "G4"], ["A2", "E3"]),
        ("Dm", "D2", ["D3", "A3", "F3", "A3"], ["D4", "F4"], ["D3", "A3"]),
        ("Bbmaj7", "Bb2", ["Bb2", "F3", "A3", "D4"], ["D4", "A4"], ["Bb2", "F3"]),
        ("F/A", "A2", ["A2", "C3", "F3", "A3"], ["C4", "A4"], ["C3", "F3"]),
        ("C(add9)", "C3", ["C3", "G3", "D4", "E3"], ["D4", "G4"], ["C3", "G3"]),
        ("Gm9", "G2", ["G2", "D3", "Bb3", "F3"], ["F4", "A4"], ["G3", "Bb3"]),
        ("Dm/A", "A2", ["A2", "D3", "F3", "A3"], ["D4", "F4"], ["D3", "A3"]),
        ("A7(b9)", "A2", ["A2", "E3", "G3", "Bb3"], ["C#4", "G4"], ["A2", "E3"]),
        ("Dm(add9)", "D2", ["D3", "A3", "F3", "E4"], ["D4", "F4"], ["D3", "A3"]),
    ]

    MELODY = [
        [("D5", 1.5), ("F5", .5), ("E5", 1), ("D5", 1)],
        [("D5", .75), ("F5", .75), ("A5", 1.5), ("F5", 1)],
        [("C5", 1), ("F5", 1), ("A5", 1), ("G5", 1)],
        [("G5", 1), ("E5", 1), ("D5", .5), ("C5", 1.25), (None, .25)],
        [("D5", 1), ("G5", 1), ("A5", .5), ("Bb5", .5), ("A5", 1)],
        [("F5", 1), ("E5", .5), ("D5", .5), ("A4", 1), ("D5", 1)],
        [("F5", 1), ("D5", 1), ("C5", .5), ("D5", .5), ("F5", 1)],
        [("E5", 1), ("C#5", .5), ("E5", .5), ("A4", 1.5), (None, .5)],
        [("D5", 1), ("F5", .5), ("A5", .5), ("F5", 1), ("E5", 1)],
        [("E5", 1), ("G5", 1), ("C6", 1), ("A5", .5), ("G5", .5)],
        [("A5", 1.5), ("G5", .5), ("E5", 1), ("F5", 1)],
        [("D5", 1), ("F5", 1), ("A5", .5), ("Bb5", .5), ("A5", 1)],
        [("G5", 1.5), ("F5", .5), ("D5", 1), ("Bb4", 1)],
        [("A4", .5), ("D5", .5), ("F5", 1), ("E5", 1), ("D5", 1)],
        [("C#5", 1), ("E5", .5), ("G5", .5), ("A5", 1), ("G5", .75), (None, .25)],
        [("F5", 1), ("E5", .5), ("F5", .5), ("D5", 1.5), (None, .5)],
        [("F5", 1), ("D5", .5), ("F5", .5), ("A5", 1), ("Bb5", 1)],
        [("G5", 1), ("E5", 1), ("G5", .5), ("A5", .5), ("C6", 1)],
        [("A5", 1), ("F5", .5), ("E5", .5), ("D5", 1), ("F5", 1)],
        [("A5", 1), ("C6", 1), ("A5", .5), ("G5", .5), ("F5", 1)],
        [("Bb5", 1), ("A5", .5), ("F5", .5), ("D5", 1), ("F5", 1)],
        [("G5", 1), ("A5", .5), ("Bb5", .5), ("D6", 1), ("C6", 1)],
        [("A5", .5), ("G5", .5), ("E5", 1), ("D5", 1), ("E5", 1)],
        [("E5", .5), ("G5", .5), ("A5", 2), ("C#6", .75), (None, .25)],
        [("D6", 1.5), ("A5", .5), ("F5", 1), ("E5", 1)],
        [("F5", .5), ("A5", .5), ("Bb5", 1), ("D6", 1), ("C6", 1)],
        [("A5", 1), ("C6", 1), ("D6", .5), ("C6", .5), ("A5", 1)],
        [("G5", 1), ("E5", .5), ("G5", .5), ("C6", 1), ("G5", .75), (None, .25)],
        [("Bb5", 1), ("A5", .5), ("G5", .5), ("D6", 1), ("Bb5", 1)],
        [("A5", 1), ("F5", 1), ("E5", .5), ("F5", .5), ("D5", 1)],
        [("C#5", 1), ("E5", 1), ("Bb5", .5), ("A5", .5), ("G5", 1)],
        [("F5", 1), ("E5", .5), ("D5", 2.25), (None, .25)],
    ]

    TRACKS = [
        {"id": "violins_1", "name": "01 · Violins I — First light", "instrument_hint": "BBC Symphony Orchestra Discover · Violins 1 · Long", "gm_program_zero_based": 40, "pan": -.56, "role": "Main lyrical motif and climax", "notes": []},
        {"id": "violins_2", "name": "02 · Violins II — Answering line", "instrument_hint": "BBC Symphony Orchestra Discover · Violins 2 · Long", "gm_program_zero_based": 40, "pan": -.22, "role": "Independent counterline; sparse until the development", "notes": []},
        {"id": "violas", "name": "03 · Violas — Inner light", "instrument_hint": "BBC Symphony Orchestra Discover · Violas · Long", "gm_program_zero_based": 41, "pan": .10, "role": "Two-note inner harmony and suspensions", "notes": []},
        {"id": "celli", "name": "04 · Celli — Moving ground", "instrument_hint": "BBC Symphony Orchestra Discover · Celli · Short or Long", "gm_program_zero_based": 42, "pan": .36, "role": "Bowed arpeggio with phrase rests and varied density", "notes": []},
        {"id": "basses", "name": "05 · Double basses — Foundation", "instrument_hint": "BBC Symphony Orchestra Discover · Basses · Long", "gm_program_zero_based": 43, "pan": .27, "role": "Concert-pitch bass roots and inversions, no sub-octave transposition", "notes": []},
        {"id": "flute", "name": "06 · Flute — Wind answers", "instrument_hint": "BBC Symphony Orchestra Discover · Flutes a3 · Long", "gm_program_zero_based": 73, "pan": -.08, "role": "Breathing responses and a distinct return of the opening motif", "notes": []},
        {"id": "horns", "name": "07 · Horns — Distant horizon", "instrument_hint": "BBC Symphony Orchestra Discover · Horns a4 · Long", "gm_program_zero_based": 60, "pan": .20, "role": "Low-mid harmonic support and restrained sectional swells", "notes": []},
    ]
    BY_ID = {t["id"]: t for t in TRACKS}


    def base_velocity(bar: int) -> int:
        if bar < 8:
            return 68 + bar // 2
        if bar < 16:
            return 78 + (bar - 8) // 3
        if bar < 24:
            return 78 + (bar - 16) * 2
        return [99, 101, 99, 96, 94, 88, 86, 73][bar - 24]


    def add(track_id: str, bar: int, offset: float, name: str, duration: float, velocity: int, articulation: str = "long") -> None:
        assert 0 <= offset < 4 and 0 < duration <= 128 - (bar * 4 + offset)
        note = pitch(name)
        assert 0 <= note <= 127 and 1 <= velocity <= 127
        beat = bar * 4 + offset
        BY_ID[track_id]["notes"].append({
            "midi": note, "pitch": name, "start_beat": beat,
            "duration_beats": duration, "start_seconds": beat * BEAT_SECONDS,
            "duration_seconds": duration * BEAT_SECONDS, "velocity": velocity,
            "velocity_normalized": velocity / 127, "bar": bar + 1,
            "section": bar // 8 + 1, "articulation_intent": articulation,
        })


    for bar, melody in enumerate(MELODY):
        assert math.isclose(sum(d for _, d in melody), 4)
        position = 0.0
        for idx, (name, duration) in enumerate(melody):
            if name is not None:
                accent = 4 if position == 0 else (1 if position == 2 else -2)
                gate = .96 if duration >= 1 else .90
                add("violins_1", bar, position, name, duration * gate, base_velocity(bar) + accent, "lyrical separated bow")
            position += duration

    # Each counterline is written independently and fits around the lead's breathing points.
    COUNTER = {
        3: [(0, "A4", 1.9), (2, "C5", .9), (3, "A4", .8)],
        4: [(0, "G4", 1.8), (2, "E4", 1.7)],
        6: [(0, "A4", 1.8), (2, "F4", 1.6)],
        7: [(0, "Bb4", 1.8), (2, "A4", .8), (3, "G4", .7)],
        8: [(0, "G4", 1.8), (2, "C#5", 1.5)],
        9: [(0, "A4", 1.9), (2, "D5", 1.8)],
        10: [(0, "G4", 1.8), (2, "E4", .9), (3, "G4", .8)],
        11: [(0, "E5", 1.8), (2, "C5", 1.8)],
        12: [(0, "F4", 1.9), (2, "D5", 1.7)],
        13: [(0, "Bb4", 1.8), (2, "A4", .9), (3, "G4", .8)],
        14: [(0, "F4", 1.8), (2, "A4", 1.7)],
        15: [(0, "G4", 1.8), (2, "E5", 1.6)],
        16: [(0, "A4", 1.8), (2, "F4", 1.4)],
        17: [(0, "D5", .9), (1, "C5", .9), (2, "Bb4", 1.8)],
        18: [(0, "E5", .9), (1, "D5", .9), (2, "C5", 1.8)],
        19: [(0, "F4", .9), (1, "A4", .9), (2, "C5", .9), (3, "A4", .8)],
        20: [(0, "F5", 1.8), (2, "E5", .9), (3, "C5", .8)],
        21: [(0, "F5", .9), (1, "D5", .9), (2, "Bb4", 1.8)],
        22: [(0, "Bb4", 1.8), (2, "F5", 1.8)],
        23: [(0, "D5", 1.8), (2, "G4", 1.7)],
        24: [(0, "C#5", .9), (1, "E5", .9), (2, "G5", 1.5)],
        25: [(0, "A4", .9), (1, "D5", .9), (2, "F5", 1.8)],
        26: [(0, "D5", 1.8), (2, "F5", .9), (3, "A5", .8)],
        27: [(0, "F5", 1.8), (2, "E5", .9), (3, "C5", .8)],
        28: [(0, "E5", 1.8), (2, "D5", .9), (3, "C5", .7)],
        29: [(0, "D5", 1.8), (2, "F5", 1.8)],
        30: [(0, "F5", 1.8), (2, "A4", 1.8)],
        31: [(0, "G4", 1.8), (2, "C#5", 1.7)],
        32: [(0, "A4", 1.2), (1.5, "F4", 2.25)],
    }
    for bar_no, notes in COUNTER.items():
        for offset, name, duration in notes:
            add("violins_2", bar_no - 1, offset, name, duration, base_velocity(bar_no - 1) - 13, "counterline bow")

    for bar, (label, bass, arpeggio, viola, horn) in enumerate(HARMONY):
        v = base_velocity(bar)
        # Sustained inner voices are re-bowed gently; not all parts attack every downbeat.
        onset = .04 if bar % 2 == 0 else .10
        length = 3.60 if bar % 8 not in (7,) else 3.25
        if bar == 31:
            onset, length = 0, 3.85
        for name in viola:
            add("violas", bar, onset, name, length, v - 20, "soft long")
        # The two sus4 dominant bars resolve in the inner voice before the next chord.
        if bar == 7:
            old = BY_ID["violas"]["notes"][-2]
            old["pitch"], old["midi"], old["duration_beats"], old["duration_seconds"] = "D4", pitch("D4"), 1.75, 1.75 * BEAT_SECONDS
            add("violas", bar, 2, "C#4", 1.3, v - 18, "suspension resolution")
        if bar == 3:
            # C-sus resolves F4→E4 rather than persisting as an arbitrary cluster.
            add("violas", bar, 0, "F4", 1.8, v - 24, "suspension")
            add("violas", bar, 2, "E4", 1.6, v - 24, "suspension resolution")

        if bar == 31:
            for name in ["D3", "A3", "F3"]:
                add("celli", bar, 0, name, 3.85, v - 15, "final broad chord")
        else:
            # Sparse quarters in the introduction, eighth-note motion in the central build.
            eighths = 8 <= bar <= 14 or 17 <= bar <= 29
            steps = 8 if eighths else 4
            step = 4 / steps
            order = [0, 1, 2, 1, 0, 3, 2, 1] if eighths else [0, 1, 2, 1]
            for j in range(steps):
                if bar % 8 == 7 and j == steps - 1:
                    continue  # breathing space at each eight-bar cadence
                vel = v - 22 + (5 if j in (0, steps // 2) else -2)
                add("celli", bar, j * step, arpeggio[order[j]], step * (.80 if eighths else .86), vel, "light detached bow")

        if bar in (15, 31):
            add("basses", bar, 0, bass, 3.82, v - 18, "long foundation")
        elif 16 <= bar <= 30:
            add("basses", bar, 0, bass, 1.75, v - 13, "broad pulse")
            add("basses", bar, 2, bass, 1.65, v - 17, "broad pulse")
        else:
            add("basses", bar, 0, bass, 3.65 if bar % 8 != 7 else 3.2, v - 16, "long foundation")

        # Horn entrances leave ample space; their density grows with the development.
        if bar in (0, 2, 6, 8, 10, 12, 14, 16, 17, 18, 20, 21, 22, 23, 24, 25, 26, 28, 29, 30, 31):
            offset = 0 if bar >= 16 or bar == 0 else .5
            duration = (3.65 if bar == 31 else 3.3) - offset
            if bar in (17, 21, 23):
                duration = 2.75
            for name in horn:
                name = {"A2": "A3", "Bb2": "Bb3"}.get(name, name)
                add("horns", bar, offset, name, duration, v - (22 if bar < 16 else 16), "restrained sustained swell")

    # Flute lines answer the violin rather than copying it continuously; commas are breath gaps.
    FLUTE = {
        8: [(2, "E5", .45), (2.5, "G5", .45), (3, "A5", .65)],
        10: [(2, "G5", .45), (2.5, "E5", .45), (3, "C5", .75)],
        12: [(2.5, "F5", .45), (3, "D5", .7)],
        14: [(1.5, "A5", .45), (2, "F5", .7), (3, "E5", .7)],
        16: [(0, "D5", 1.4), (1.5, "F5", .45), (2, "E5", .7), (3, "D5", .7)],
        17: [(2, "F5", .45), (2.5, "A5", .45), (3, "Bb5", .75)],
        18: [(2, "G5", .9), (3, "E5", .75)],
        20: [(2, "C6", .7), (3, "A5", .75)],
        21: [(2, "D6", .7), (3, "Bb5", .75)],
        22: [(2, "Bb5", .45), (2.5, "A5", .45), (3, "G5", .7)],
        24: [(0, "E5", .45), (0.5, "G5", .45), (1, "A5", 1.4), (3, "C#6", .7)],
        25: [(0, "F5", 1.4), (2, "A5", .8), (3, "D6", .75)],
        26: [(0, "D6", 1.4), (2, "C6", .8), (3, "A5", .75)],
        27: [(2, "F6", .45), (2.5, "E6", .45), (3, "C6", .75)],
        28: [(2, "E6", .45), (2.5, "D6", .45), (3, "C6", .65)],
        29: [(2, "D6", .8), (3, "Bb5", .75)],
        30: [(2, "A5", .45), (2.5, "F5", .45), (3, "E5", .7)],
        31: [(0, "E5", .85), (1, "G5", .85), (2, "A5", .45), (2.5, "A5", .45), (3, "C#6", .7)],
        32: [(0, "F5", .85), (1, "E5", .45), (1.5, "D5", 2.2)],
    }
    for bar_no, notes in FLUTE.items():
        for offset, name, duration in notes:
            add("flute", bar_no - 1, offset, name, duration, base_velocity(bar_no - 1) - 7, "separate breath attack")


    for part in TRACKS:
        part["notes"].sort(key=lambda n: (n["start_beat"], n["midi"]))
        part["concert_pitch"] = True
        part["midi_range"] = [min(n["midi"] for n in part["notes"]), max(n["midi"] for n in part["notes"])]
        part["note_count"] = len(part["notes"])
        # Monophonic winds/lead/basses must never overlap a repeated note, even at a re-attack.
        by_pitch = {}
        for note in part["notes"]:
            previous = by_pitch.get(note["midi"])
            if previous:
                assert previous["start_beat"] + previous["duration_beats"] <= note["start_beat"] + 1e-9
            by_pitch[note["midi"]] = note

    score = {
        "schema": "noctave.original_orchestral_score/1",
        "title": "First Light / Cahaya Pertama",
        "provenance": "Original composition written for this demonstration. No Ruu audio, humming, transcription, or pre-existing melody was used.",
        "tempo_bpm": BPM, "meter": [4, 4], "key": "D minor", "bars": BARS,
        "duration_beats": BARS * 4, "duration_seconds": BARS * 4 * BEAT_SECONDS,
        "pitch_convention": "Concert/sounding MIDI pitch; no automatic octave transposition, no keyswitch notes.",
        "instrument_mapping_status": "Composition hints only; validate installed BBC presets and ranges before rendering.",
        "performance_intent": "Velocity carries phrasing in the portable score. The renderer may translate dynamics to supported BBC expression controls after verifying the preset. No claim of audio validation is made by this file.",
        "sections": SECTIONS,
        "harmony": [{"bar": b + 1, "chord": h[0], "bass_pitch": h[1]} for b, h in enumerate(HARMONY)],
        "tracks": TRACKS,
    }

    return score


def midi_text(value: str) -> str:
    return value.replace("—", "-").replace("–", "-").replace("·", "-").replace("→", "to")


def conductor(score: dict) -> mido.MidiTrack:
    track = mido.MidiTrack()
    events = [
        (0, mido.MetaMessage("track_name", name="First Light - original orchestral study")),
        (0, mido.MetaMessage("set_tempo", tempo=mido.bpm2tempo(BPM))),
        (0, mido.MetaMessage("time_signature", numerator=4, denominator=4)),
        (0, mido.MetaMessage("key_signature", key="Dm")),
        (0, mido.MetaMessage("copyright", text="Original score composed for the Noctave Lab orchestral Auto Mix demonstration; no transcription or source-song reuse.")),
    ]
    for section in score["sections"]:
        events.append((round(section["start_beat"] * PPQ), mido.MetaMessage("marker", text=midi_text(section["name"]))))
    for bar, harmony in enumerate(score["harmony"]):
        chord = harmony["chord"]
        events.append((bar * 4 * PPQ, mido.MetaMessage("text", text=midi_text(f"Bar {bar + 1}: {chord}"))))
    last = 0
    for tick, msg in sorted(events, key=lambda e: e[0]):
        track.append(msg.copy(time=tick - last))
        last = tick
    track.append(mido.MetaMessage("end_of_track", time=BARS * 4 * PPQ - last))
    return track


def note_track(part: dict, channel: int) -> mido.MidiTrack:
    track = mido.MidiTrack()
    track.append(mido.MetaMessage("track_name", name=midi_text(part["name"])))
    track.append(mido.Message("program_change", channel=channel, program=part["gm_program_zero_based"]))
    track.append(mido.Message("control_change", channel=channel, control=10, value=round((part["pan"] + 1) * 63.5)))
    events = []
    for note in part["notes"]:
        start = round(note["start_beat"] * PPQ)
        end = round((note["start_beat"] + note["duration_beats"]) * PPQ)
        events.append((start, 1, mido.Message("note_on", channel=channel, note=note["midi"], velocity=note["velocity"])))
        events.append((end, 0, mido.Message("note_off", channel=channel, note=note["midi"], velocity=0)))
    last = 0
    for tick, _priority, msg in sorted(events, key=lambda e: (e[0], e[1], e[2].note)):
        track.append(msg.copy(time=tick - last))
        last = tick
    track.append(mido.MetaMessage("end_of_track", time=BARS * 4 * PPQ - last))
    return track



def json_bytes(value: dict) -> bytes:
    """Canonical UTF-8 and LF output, independent of the host console/newline mode."""
    return json.dumps(value, indent=2, ensure_ascii=False).encode("utf-8")


def build_artifacts(score: dict) -> tuple[dict[str, bytes], dict]:
    parts = score["tracks"]
    receipt = {
        "title": score["title"], "bars": BARS, "tempo_bpm": BPM,
        "duration_seconds": score["duration_seconds"],
        "total_notes": sum(t["note_count"] for t in parts),
        "tracks": [{k: t[k] for k in ("id", "role", "note_count", "midi_range", "pan")} for t in parts],
        "verification": {
            "all_note_durations_positive": True,
            "all_pitches_and_velocities_legal": True,
            "no_same_pitch_overlap_within_any_part": True,
            "no_audio_rendered": True,
        },
    }
    artifacts = {"score.json": json_bytes(score), "score-receipt.json": json_bytes(receipt)}
    combined = mido.MidiFile(type=1, ticks_per_beat=PPQ)
    combined.tracks.append(conductor(score))
    for channel, part in enumerate(parts):
        combined.tracks.append(note_track(part, channel))
        single = mido.MidiFile(type=1, ticks_per_beat=PPQ)
        single.tracks.extend([conductor(score), note_track(part, 0)])
        buffer = BytesIO()
        single.save(file=buffer)
        artifacts[f"{channel + 1:02d}-{part['id']}.mid"] = buffer.getvalue()
    buffer = BytesIO()
    combined.save(file=buffer)
    artifacts["First-Light-orchestra.mid"] = buffer.getvalue()
    return artifacts, receipt


def write_score(new_output_dir: Path) -> dict:
    destination = new_output_dir.expanduser().resolve()
    if destination.exists():
        raise FileExistsError(f"Output already exists; choose a NEW directory: {destination}")
    # Build everything before creating the destination, so musical/serialization errors
    # cannot leave a partial output directory. No generated filename contains a path.
    artifacts, receipt = build_artifacts(compose_score())
    destination.mkdir(parents=True, exist_ok=False)
    for name, payload in artifacts.items():
        if Path(name).name != name:
            raise ValueError(f"Generated filename must stay inside output: {name}")
        with (destination / name).open("xb") as stream:
            stream.write(payload)
    return receipt


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("new_output_dir", type=Path, help="New folder for score.json and eight MIDI files; must not exist")
    args = parser.parse_args(argv)
    try:
        receipt = write_score(args.new_output_dir)
    except (OSError, ValueError) as error:
        parser.error(str(error))
    if hasattr(sys.stdout, "reconfigure"):
        sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    print(json.dumps(receipt, indent=2, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
