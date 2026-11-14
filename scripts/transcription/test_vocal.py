import unittest
from unittest.mock import patch
import numpy as np
import vocal
from vocal import fundamental_support


class VocalTests(unittest.TestCase):
    def test_vocal_fundamental_work_is_included_in_analysis_progress(self):
        events = []
        def neural(audio, rate, assets, device, progress, check, work, role):
            for percent in [0, 50, 100]:
                progress({"phase": "analysis", "percent": percent, "message": "neural"})
            return {"notes": [], "model": {}, "warnings": []}
        def fundamental(signal, progress, check, channel):
            for percent in [50, 100]:
                progress({"phase": "analysis", "percent": percent, "message": "vocal"})
            return np.arange(10) * .01, np.full(10, np.nan), np.zeros(10)
        audio = np.column_stack([np.ones(800), -np.ones(800)]).astype(np.float32)
        with patch.object(vocal, "transcribe_sustained", neural), patch.object(vocal, "_fundamental", fundamental):
            vocal.transcribe(audio, 8000, None, "cpu", events.append, lambda: None, None)
        values = [event["percent"] for event in events]
        self.assertEqual(values, sorted(values))
        self.assertEqual(values[2], 70)
        self.assertEqual(values[-1], 100)

    def test_vowel_partial_changes_do_not_create_extra_singers(self):
        times = np.arange(200) * .01
        fundamental = 64 + .18 * np.sin(2 * np.pi * 5 * times)
        track = (times, fundamental, np.ones(200))
        notes = [{"pitch": pitch, "start_seconds": .1, "duration_seconds": 1.7, "channels": [0]}
                 for pitch in [64, 76, 88, 92]]
        result = fundamental_support(notes, {0: track})
        self.assertEqual([note["pitch"] for note in result], [64])

    def test_new_fundamental_and_repeated_syllables_remain_separate(self):
        times = np.arange(200) * .01
        pitches = np.where(times < 1, 64.05, 71.1)
        track = (times, pitches, np.ones(200))
        notes = [{"pitch": pitch, "start_seconds": start, "duration_seconds": .35, "channels": [0]}
                 for pitch, start in [(64, .1), (64, .6), (71, 1.1), (83, 1.1)]]
        result = fundamental_support(notes, {0: track})
        self.assertEqual([note["pitch"] for note in result], [64, 64, 71])

    def test_opposite_stereo_fundamentals_keep_independent_channel_evidence(self):
        times = np.arange(100) * .01
        tracks = {0: (times, np.full(100, 64.1), np.ones(100)),
                  1: (times, np.full(100, 71.1), np.ones(100))}
        notes = [{"pitch": pitch, "start_seconds": .1, "duration_seconds": .7, "channels": [0, 1]}
                 for pitch in (64, 71)]
        result = fundamental_support(notes, tracks)
        self.assertEqual([note["channels"] for note in result], [[0], [1]])

    def test_unvoiced_residue_does_not_validate_a_note(self):
        times = np.arange(100) * .01
        result = fundamental_support([{"pitch": 64, "start_seconds": .1, "duration_seconds": .7, "channels": [0]}],
                                     {0: (times, np.full(100, np.nan), np.zeros(100))})
        self.assertEqual(result, [])

    def test_previous_vowel_release_does_not_form_a_chord_with_next_syllable(self):
        times = np.arange(200) * .01
        track = (times, np.where(times < 1, 64.05, 71.1), np.ones(200))
        result = fundamental_support([
            {"pitch": 64, "start_seconds": .1, "duration_seconds": 1.3, "channels": [0]},
            {"pitch": 71, "start_seconds": 1.0, "duration_seconds": .8, "channels": [0]},
        ], {0: track})
        self.assertEqual(len(result), 2)
        self.assertAlmostEqual(result[0]["start_seconds"] + result[0]["duration_seconds"], 1.0)


if __name__ == "__main__":
    unittest.main()
