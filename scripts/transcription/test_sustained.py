"""Behavior checks for independent pitches, articulation and sample-time stitching.

Synthetic neural evidence tests the decoder's contracts, not a claim of model
accuracy. A separate real-model audio smoke is recorded in .validation.
"""
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import numpy as np

import sustained as s


def evidence(duration=3.0):
    times = np.arange(int(np.ceil(duration * s.RATE / s.STFT_HOP))) * s.STFT_HOP / s.RATE
    count = len(times)
    return {"t": times, "env": np.zeros((88, count), np.float32),
            "harm": np.zeros((88, count), np.float32), "note": np.zeros((88, count), np.float32),
            "onset": np.zeros((88, count), np.float32), "contour": np.zeros((88, count), np.float32),
            "rms": np.full(count, .1, np.float32), "breath": np.full(count, .005, np.float32)}


def add_note(q, pitch, start, end, level=.035, probability=.80, onset=.80, contour=.70):
    index = pitch - 21
    active = (q["t"] >= start) & (q["t"] < end)
    q["env"][index, active] = level
    q["harm"][index, active] = .3 * level
    q["note"][index, active] = probability
    q["contour"][index, active] = contour
    q["onset"][index] += onset * np.exp(-.5 * ((q["t"] - start) / .02) ** 2)


class FakeSession:
    """Sample-aware output makes a stitch drift observable without an ML model."""
    def __init__(self):
        self.calls = 0

    def run(self, names, feed):
        self.calls += 1
        audio = feed["serving_default_input_2:0"][0, :, 0]
        samples = audio[np.minimum(np.arange(172) * 256, len(audio) - 1)]
        note = np.zeros((1, 172, 88), np.float32)
        onset = note.copy()
        contour = np.zeros((1, 172, 264), np.float32)
        active = np.abs(samples) > .2
        note[0, active, 48] = .9
        onset[0, active, 48] = .8
        contour[0, active, 144] = .8
        return [note, onset, contour]


class SustainedTests(unittest.TestCase):
    def articulation_gap(self):
        q = evidence(2.0)
        add_note(q, 76, .2, 1.6)
        gap = (q["t"] >= .75) & (q["t"] < .89)
        q["note"][55, gap] = .11
        q["onset"][55] += .9 * np.exp(-.5 * ((q["t"] - .89) / .013) ** 2)
        dip = 1 - .85 * np.exp(-.5 * ((q["t"] - .865) / .015) ** 2)
        q["env"][55] *= dip
        q["harm"][55] *= dip
        q["rms"] *= np.sqrt(dip)
        return q

    def test_expanded_release_never_consolidates_a_confirmed_reattack(self):
        q = self.articulation_gap()
        before = {key: value.tobytes() for key, value in q.items()}
        notes = s._segment(q, 2.0, 0, "flute", lambda: None)
        self.assertEqual(len(notes), 2)
        self.assertEqual([note["reattack"] for note in notes], [False, True])
        self.assertAlmostEqual(notes[1]["start_seconds"], .89, delta=.05)
        self.assertTrue(all(note["duration_seconds"] >= s.MIN_NOTE for note in notes))
        self.assertLess(notes[0]["start_seconds"] + notes[0]["duration_seconds"], notes[1]["start_seconds"])
        self.assertEqual({key: value.tobytes() for key, value in q.items()}, before)

    def test_two_breaths_survive_continuous_opposite_channel_and_midi_serialization(self):
        import engine
        import mido
        for renewed in (True, False):
            with self.subTest(renewed=renewed), tempfile.TemporaryDirectory() as directory:
                if renewed:
                    q = self.articulation_gap()
                else:
                    q = evidence(2.0)
                    add_note(q, 76, .2, 1.6)
                    q["env"][55] *= 1 + .35 * np.sin(2 * np.pi * 5.3 * q["t"])
                    for onset in np.arange(.55, 1.5, 1 / 5.3):
                        q["onset"][55] += .65 * np.exp(-.5 * ((q["t"] - onset) / .02) ** 2)
                left = s._segment(q, 2.0, 0, "flute", lambda: None)
                right = {**left[0], "duration_seconds": 1.4, "channels": [1], "confidence": .95,
                         "reattack": False}
                merged = engine.merge_channel_notes(left + [right], 2.0, "flute")
                expected = 2 if renewed else 1
                self.assertEqual(len(merged), expected)
                path = Path(directory) / "wind.mid"
                engine.write_midi(path, merged, [], "flute")
                events = list(mido.MidiFile(path))
                attacks = [index for index, event in enumerate(events)
                           if event.type == "note_on" and event.velocity > 0]
                releases = [index for index, event in enumerate(events) if event.type == "note_off"]
                self.assertEqual(len(attacks), expected)
                self.assertEqual(len(releases), expected)
                self.assertTrue(all(events[index].note == 76 for index in attacks + releases))
                if renewed:
                    self.assertLess(releases[0], attacks[1])
                    self.assertTrue(merged[1]["reattack"])
                    self.assertLess(merged[0]["start_seconds"] + merged[0]["duration_seconds"],
                                    merged[1]["start_seconds"])

    def test_overlapping_confidence_regions_without_attack_renewal_stay_one_note(self):
        q = evidence(2.0)
        add_note(q, 76, .2, 1.6)
        q["note"][55, (q["t"] >= .75) & (q["t"] < .89)] = .11
        notes = s._segment(q, 2.0, 0, "flute", lambda: None)
        self.assertEqual(len(notes), 1)
        self.assertFalse(notes[0]["reattack"])

    def test_three_chord_tones_keep_independent_offsets_and_overlaps(self):
        q = evidence()
        expected = [(48, .25, 1.2), (55, .25, 1.8), (64, .25, 2.5)]
        for pitch, start, end in expected:
            add_note(q, pitch, start, end)
        notes = s._segment(q, 3.0, 0, "strings", lambda: None)
        self.assertEqual([n["pitch"] for n in notes], [48, 55, 64])
        for note, (_, start, end) in zip(notes, expected):
            self.assertAlmostEqual(note["start_seconds"], start, delta=.025)
            self.assertAlmostEqual(note["start_seconds"] + note["duration_seconds"], end, delta=.025)
        self.assertTrue(all(n["start_seconds"] < .3 < n["start_seconds"] + n["duration_seconds"] for n in notes))

    def test_quiet_upper_melody_survives_loud_bass_without_voice_limit(self):
        q = evidence()
        add_note(q, 40, .2, 2.7, level=.20)
        for pitch, start, end in [(84, .4, .9), (86, 1.0, 1.5), (88, 1.6, 2.1)]:
            add_note(q, pitch, start, end, level=.0012, probability=.32, onset=.50, contour=.65)
        notes = s._segment(q, 3.0, 0, "strings", lambda: None)
        self.assertEqual(sorted(n["pitch"] for n in notes), [40, 84, 86, 88])
        bass = next(n for n in notes if n["pitch"] == 40)
        self.assertGreater(bass["duration_seconds"], 2.4)

    def test_breath_renewal_splits_two_same_pitch_attacks_without_gap(self):
        q = evidence()
        add_note(q, 76, .2, 2.5)
        index = 76 - 21
        q["onset"][index] += .75 * np.exp(-.5 * ((q["t"] - 1.10) / .02) ** 2)
        q["breath"][q["t"] >= 1.08] *= 2.5
        notes = s._segment(q, 3.0, 0, "flute", lambda: None)
        self.assertEqual(len(notes), 2)
        self.assertEqual([n["pitch"] for n in notes], [76, 76])
        self.assertAlmostEqual(notes[1]["start_seconds"], 1.10, delta=.09)
        self.assertLessEqual(notes[0]["start_seconds"] + notes[0]["duration_seconds"], notes[1]["start_seconds"])

    def test_wind_brightness_without_pitch_interruption_needs_a_strong_learned_attack(self):
        for role in ("flute", "wind", "auto"):
            for pitch, attack in ((60, .8), (79, 1.4)):
                for onset, expected in ((.46, 1), (.60, 1), (.69, 1), (.75, 2), (.90, 2)):
                    with self.subTest(role=role, pitch=pitch, attack=attack, onset=onset):
                        q = evidence()
                        add_note(q, pitch, .2, 2.5)
                        q["onset"][pitch - 21] += onset * np.exp(-.5 * ((q["t"] - attack) / .02) ** 2)
                        q["breath"][q["t"] >= attack - .02] *= 2.5
                        before = {key: value.tobytes() for key, value in q.items()}
                        notes = s._segment(q, 3.0, 0, role, lambda: None)
                        self.assertEqual(len(notes), expected)
                        self.assertEqual([note["pitch"] for note in notes], [pitch] * expected)
                        if expected == 2:
                            self.assertTrue(notes[1]["reattack"])
                            self.assertAlmostEqual(notes[1]["start_seconds"], attack, delta=.09)
                            self.assertLessEqual(notes[0]["start_seconds"] + notes[0]["duration_seconds"],
                                                 notes[1]["start_seconds"])
                        self.assertEqual({key: value.tobytes() for key, value in q.items()}, before)

    def test_brightness_guard_retains_vocal_phoneme_candidates(self):
        q = evidence()
        add_note(q, 64, .2, 2.5)
        q["onset"][64 - 21] += .60 * np.exp(-.5 * ((q["t"] - 1.1) / .02) ** 2)
        q["breath"][q["t"] >= 1.08] *= 2.5
        vocal = s._segment(q, 3.0, 0, "vocal", lambda: None)
        wind = s._segment(q, 3.0, 0, "flute", lambda: None)
        strings = s._segment(q, 3.0, 0, "strings", lambda: None)
        self.assertEqual(len(vocal), 2)
        self.assertTrue(vocal[1]["reattack"])
        self.assertEqual(len(wind), 1)
        self.assertEqual(len(strings), 1)

    def test_wind_pitch_specific_interruption_preserves_a_modest_learned_attack(self):
        for role in ("flute", "wind", "auto"):
            with self.subTest(role=role):
                q = evidence()
                pitch, attack = 71, 1.1
                add_note(q, pitch, .2, 2.5)
                q["onset"][pitch - 21] += .55 * np.exp(-.5 * ((q["t"] - attack) / .02) ** 2)
                dip = 1 - .85 * np.exp(-.5 * ((q["t"] - (attack - .025)) / .015) ** 2)
                q["env"][pitch - 21] *= dip
                q["harm"][pitch - 21] *= dip
                notes = s._segment(q, 3.0, 0, role, lambda: None)
                self.assertEqual(len(notes), 2)
                self.assertTrue(notes[1]["reattack"])
                self.assertAlmostEqual(notes[1]["start_seconds"], attack, delta=.065)

    def test_periodic_vibrato_and_amplitude_modulation_keep_one_note(self):
        q = evidence()
        add_note(q, 83, .2, 2.7)
        index = 83 - 21
        q["env"][index] *= 1 + .35 * np.sin(2 * np.pi * 5.3 * q["t"])
        for onset in np.arange(.55, 2.6, 1 / 5.3):
            q["onset"][index] += .65 * np.exp(-.5 * ((q["t"] - onset) / .02) ** 2)
        notes = s._segment(q, 3.0, 0, "flute", lambda: None)
        self.assertEqual(len(notes), 1)
        self.assertGreater(notes[0]["duration_seconds"], 2.4)

    def test_regular_sharp_tonguing_retains_six_same_pitch_attacks(self):
        for dip in (.75, .80, .85, .90):
            q = evidence(2.0)
            add_note(q, 76, .2, 1.8)
            index = 76 - 21
            attacks = [.55, .75, .95, 1.15, 1.35]
            amplitude = np.ones_like(q["t"])
            for attack in attacks:
                q["onset"][index] += .90 * np.exp(-.5 * ((q["t"] - attack) / .013) ** 2)
                amplitude -= dip * np.exp(-.5 * ((q["t"] - (attack - .025)) / .018) ** 2)
            q["env"][index] *= amplitude
            q["harm"][index] *= amplitude
            q["rms"] *= np.sqrt(amplitude)
            notes = s._segment(q, 2.0, 0, "flute", lambda: None)
            self.assertEqual(len(notes), 6, f"dip={dip}")
            self.assertEqual([note["pitch"] for note in notes], [76] * 6)
            self.assertEqual([note["reattack"] for note in notes], [False] + [True] * 5)
            for note, attack in zip(notes[1:], attacks):
                self.assertAlmostEqual(note["start_seconds"], attack, delta=.065)
            self.assertTrue(all(a["start_seconds"] + a["duration_seconds"] <= b["start_seconds"]
                                for a, b in zip(notes, notes[1:])))

    def test_smooth_deep_periodic_modulation_with_neural_peaks_is_still_one_note(self):
        q = evidence(2.0)
        add_note(q, 76, .2, 1.8)
        index = 76 - 21
        amplitude = 1 + .65 * np.sin(2 * np.pi * 5 * q["t"])
        q["env"][index] *= amplitude
        q["harm"][index] *= amplitude
        q["rms"] *= np.sqrt(amplitude)
        for attack in [.55, .75, .95, 1.15, 1.35]:
            q["onset"][index] += .90 * np.exp(-.5 * ((q["t"] - attack) / .013) ** 2)
        notes = s._segment(q, 2.0, 0, "flute", lambda: None)
        self.assertEqual(len(notes), 1)

    def test_other_pitch_periodic_attacks_do_not_split_a_held_flute(self):
        q = evidence(2.0)
        add_note(q, 76, .2, 1.8)
        index = 76 - 21
        for attack in [.55, .75, .95, 1.15, 1.35]:
            q["onset"][index] += .90 * np.exp(-.5 * ((q["t"] - attack) / .013) ** 2)
            q["rms"] += .30 * np.exp(-.5 * ((q["t"] - attack) / .018) ** 2)
        notes = s._segment(q, 2.0, 0, "flute", lambda: None)
        self.assertEqual(len(notes), 1)

    def test_weak_co_moving_harmonic_is_rejected_but_independent_octave_survives(self):
        q = evidence()
        add_note(q, 48, .2, 2.7)
        add_note(q, 60, .2, 2.7, level=.008, probability=.38, onset=.30, contour=.30)
        modulation = 1 + .30 * np.sin(2 * np.pi * 1.3 * q["t"])
        q["env"][27] *= modulation
        q["env"][39] *= modulation
        notes = s._segment(q, 3.0, 0, "strings", lambda: None)
        self.assertEqual([n["pitch"] for n in notes], [48])
        q = evidence()
        add_note(q, 48, .2, 2.5)
        add_note(q, 60, .8, 2.7, level=.008, probability=.38, onset=.35, contour=.40)
        notes = s._segment(q, 3.0, 0, "strings", lambda: None)
        self.assertEqual(sorted(n["pitch"] for n in notes), [48, 60])

    def test_wind_key_release_does_not_hold_exponential_room_tail(self):
        q = evidence()
        add_note(q, 76, .2, 2.6)
        index = 76 - 21
        tail = q["t"] >= 1.7
        q["env"][index, tail] *= np.exp(-5 * (q["t"][tail] - 1.7))
        q["note"][index, tail] *= np.exp(-3 * (q["t"][tail] - 1.7))
        notes = s._segment(q, 3.0, 0, "flute", lambda: None)
        self.assertEqual(len(notes), 1)
        end = notes[0]["start_seconds"] + notes[0]["duration_seconds"]
        self.assertLess(end, 1.85)
        self.assertGreater(end, 1.65)

    def test_short_confidence_gap_with_continuous_pitch_energy_is_not_a_second_bow(self):
        q = evidence()
        add_note(q, 64, .2, 2.7)
        q["note"][64 - 21, (q["t"] > 1.4) & (q["t"] < 1.5)] = .10
        notes = s._segment(q, 3.0, 0, "strings", lambda: None)
        self.assertEqual(len(notes), 1)
        self.assertGreater(notes[0]["duration_seconds"], 2.4)

    def test_brief_neural_ghost_is_not_extended_into_a_long_sustained_note(self):
        q = evidence()
        add_note(q, 76, .2, 2.7, probability=.18, onset=.30, contour=.25)
        q["note"][76 - 21, (q["t"] >= .75) & (q["t"] < .84)] = .60
        notes = s._segment(q, 3.0, 0, "strings", lambda: None)
        self.assertEqual(notes, [])

    def test_window_timestamps_do_not_accumulate_drift_over_120_windows(self):
        times = np.concatenate([s._window_times(index) for index in range(120)])
        self.assertTrue(np.all(np.diff(times) > 0))
        for index in (0, 1, 39, 79, 119):
            self.assertAlmostEqual(s._window_times(index)[0], index * s.MODEL_HOP / s.RATE, places=12)
        nominal_flattened = np.arange(len(times)) * s.FRAME_HOP / s.RATE
        self.assertGreater(nominal_flattened[-1] - times[-1], .9)
        self.assertAlmostEqual(times[-1], (119 * s.MODEL_HOP + 141 * s.FRAME_HOP) / s.RATE, places=12)

    def test_sample_aware_prediction_across_boundary_and_late_window(self):
        signal = np.zeros(round(180 * s.RATE), np.float32)
        intervals = [(1.63, 1.74), (171.1, 171.21)]
        for start, end in intervals:
            signal[round(start * s.RATE):round(end * s.RATE)] = 1
        with tempfile.TemporaryDirectory() as directory:
            raw = s._infer_channel(signal, FakeSession(), "model", 0, Path(directory), lambda: None, None)
        detected = raw["times"][raw["note"][:, 48] > .5]
        for start, end in intervals:
            selected = detected[(detected > start - .03) & (detected < end + .03)]
            self.assertGreater(len(selected), 5)
            self.assertAlmostEqual(float(selected[0]), start, delta=.015)
            self.assertAlmostEqual(float(selected[-1]), end, delta=.015)

    def test_validated_finished_window_cache_reuses_and_rejects_changed_source(self):
        signal = np.ones(7000, np.float32)
        session = FakeSession()
        with tempfile.TemporaryDirectory() as directory:
            folder = Path(directory)
            s._infer_channel(signal, session, "model", 0, folder, lambda: None, None)
            calls = session.calls
            s._infer_channel(signal, session, "model", 0, folder, lambda: None, None)
            self.assertEqual(calls, session.calls)
            signal[10] = 0
            s._infer_channel(signal, session, "model", 0, folder, lambda: None, None)
            self.assertGreater(session.calls, calls)
            self.assertFalse(list(folder.glob("*.partial")))

    def test_cancelled_inference_does_not_publish_partial_window(self):
        calls = 0
        def cancelled():
            nonlocal calls
            calls += 1
            if calls == 2:
                raise RuntimeError("cancelled")
        with tempfile.TemporaryDirectory() as directory:
            with self.assertRaisesRegex(RuntimeError, "cancelled"):
                s._infer_channel(np.ones(10000, np.float32), FakeSession(), "model", 0,
                                 Path(directory), cancelled, None)
            self.assertEqual(list(Path(directory).iterdir()), [])

    def test_acoustic_analysis_is_phase_safe_and_finds_quiet_upper_fundamental(self):
        times = np.arange(s.RATE) / s.RATE
        signal = (.20 * np.sin(2 * np.pi * 130.81 * times) + .003 * np.sin(2 * np.pi * 1046.5 * times)).astype(np.float32)
        left = s._acoustic_features(signal, lambda: None)
        right = s._acoustic_features(-signal, lambda: None)
        np.testing.assert_allclose(left["env"], right["env"], atol=1e-8)
        self.assertGreater(float(left["env"][84 - 21].max()), .001)
        self.assertEqual(float(np.max((signal + -signal) / 2)), 0)

    def test_real_audio_activity_gate_rejects_tiny_residue_despite_strong_neural_scores(self):
        times = np.arange(3 * s.RATE) / s.RATE
        signal = np.zeros(len(times), np.float32)
        voice = (times >= .2) & (times < 1.2)
        residue = (times >= 1.6) & (times < 2.6)
        signal[voice] = .20 * np.sin(2 * np.pi * 440 * times[voice])
        signal[residue] = .00008 * np.sin(2 * np.pi * 523.251 * times[residue])
        features = s._acoustic_features(signal, lambda: None)
        q = evidence()
        for name in ("env", "harm", "rms", "breath"):
            q[name] = features[name]
        for pitch, start, end in [(69, .2, 1.2), (72, 1.6, 2.6)]:
            active = (q["t"] >= start) & (q["t"] < end)
            q["note"][pitch - 21, active] = .90
            q["contour"][pitch - 21, active] = .80
            q["onset"][pitch - 21] = .90 * np.exp(-.5 * ((q["t"] - start) / .02) ** 2)
        notes = s._segment(q, 3.0, 0, "vocal", lambda: None)
        self.assertEqual([note["pitch"] for note in notes], [69])

    def test_real_quiet_upper_melody_over_bass_survives_channel_activity_gate(self):
        times = np.arange(3 * s.RATE) / s.RATE
        active = (times >= .2) & (times < 2.7)
        signal = np.zeros(len(times), np.float32)
        signal[active] = (.20 * np.sin(2 * np.pi * 130.813 * times[active])
                          + .0012 * np.sin(2 * np.pi * 1046.502 * times[active]))
        features = s._acoustic_features(signal, lambda: None)
        q = evidence()
        for name in ("env", "harm", "rms", "breath"):
            q[name] = features[name]
        for pitch in (48, 84):
            mask = (q["t"] >= .2) & (q["t"] < 2.7)
            q["note"][pitch - 21, mask] = .8 if pitch == 48 else .32
            q["contour"][pitch - 21, mask] = .7
            q["onset"][pitch - 21] = .8 * np.exp(-.5 * ((q["t"] - .2) / .02) ** 2)
        notes = s._segment(q, 3.0, 0, "strings", lambda: None)
        self.assertEqual(sorted(note["pitch"] for note in notes), [48, 84])

    def test_non44100_stereo_resampling_keeps_duration_and_channel_evidence(self):
        rate = 48000
        times = np.arange(round(.65 * rate)) / rate
        left = np.sin(2 * np.pi * 440 * times).astype(np.float32)
        audio = np.stack([left, -left], axis=1)
        with tempfile.TemporaryDirectory() as directory:
            model = Path(directory) / "basic-pitch.onnx"
            model.write_bytes(b"test model")
            with patch.object(s, "_digest", return_value=s.MODEL_SHA256), patch.object(s, "_session", return_value=FakeSession()):
                result = s.transcribe(audio, rate, directory, "auto", None, lambda: None,
                                      Path(directory) / "work", role="strings")
        self.assertEqual(result["model"]["channels_analyzed"], [0, 1])
        for note in result["notes"]:
            self.assertGreaterEqual(note["start_seconds"], 0)
            self.assertLessEqual(note["start_seconds"] + note["duration_seconds"], len(audio) / rate + 1e-6)

    def test_identical_channels_are_inferred_once_and_marked_both_channels(self):
        audio = np.ones((3000, 2), np.float32)
        with tempfile.TemporaryDirectory() as directory:
            model = Path(directory) / "basic-pitch.onnx"
            model.write_bytes(b"test model")
            fake = FakeSession()
            with patch.object(s, "_digest", return_value=s.MODEL_SHA256), patch.object(s, "_session", return_value=fake):
                result = s.transcribe(audio, s.RATE, directory, "cpu", None, lambda: None,
                                      Path(directory) / "work", role="strings")
        self.assertEqual(result["model"]["channels_analyzed"], [0])
        self.assertEqual(fake.calls, 1)
        self.assertTrue(all(note["channels"] == [0, 1] for note in result["notes"]))


if __name__ == "__main__":
    unittest.main()
