import contextlib
import io
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import numpy as np
import soundfile as sf

import engine


def note(pitch, start, length, channel=0, confidence=0.8):
    return {"pitch": pitch, "start_seconds": start, "duration_seconds": length,
            "velocity": 0.5, "confidence": confidence, "channels": [channel]}


class EngineTests(unittest.TestCase):
    def test_stereo_duplicates_merge_but_chords_and_repeated_attacks_remain(self):
        candidates = [note(40, 0.1, 1.0), note(76, 0.1, 0.4),
                      note(76, 0.109, 0.5, 1), note(76, 0.49, 0.3),
                      note(76, 0.51, 0.3, 1), note(64, 0.1, 1.5)]
        result = engine.merge_channel_notes(candidates, 2)
        self.assertEqual(len(result), 4)
        treble = [item for item in result if item["pitch"] == 76]
        self.assertEqual(len(treble), 2)
        self.assertEqual(treble[0]["channels"], [0, 1])
        self.assertLess(treble[0]["start_seconds"] + treble[0]["duration_seconds"], treble[1]["start_seconds"])
        self.assertEqual(next(item for item in result if item["pitch"] == 40)["duration_seconds"], 1.0)

    def test_close_same_channel_reattacks_are_not_collapsed(self):
        result = engine.merge_channel_notes([note(72, 0.1, 0.2), note(72, 0.125, 0.2)], 1)
        self.assertEqual(len(result), 2)
        self.assertLess(result[0]["duration_seconds"], 0.025)

    def test_slow_stereo_strings_and_interior_confidence_fragments_keep_one_bow(self):
        result = engine.merge_channel_notes([note(64, .1, 6, 0), note(64, .216, 4.2, 1),
                                              note(64, 4.43, 1.6, 1), note(47, .2, .8)], 8, "strings")
        sustained = [item for item in result if item["pitch"] == 64]
        self.assertEqual(len(sustained), 1)
        self.assertEqual(sustained[0]["start_seconds"], .1)
        self.assertEqual(sustained[0]["duration_seconds"], 6)
        self.assertEqual(sustained[0]["channels"], [0, 1])

    def test_confirmed_strings_reattack_is_retained_during_other_channel_sustain(self):
        repeated = note(64, 3, 1, 1)
        repeated["reattack"] = True
        result = engine.merge_channel_notes([note(64, .1, 5, 0), repeated], 8, "strings")
        self.assertEqual(len(result), 2)
        self.assertLess(result[0]["duration_seconds"], 2.9)

    def test_wind_attacks_are_not_fused_with_the_slow_strings_tolerance(self):
        result = engine.merge_channel_notes([note(76, .1, 1, 0), note(76, .22, .7, 1)], 2, "flute")
        self.assertEqual(len(result), 2)

    def test_release_evidence_is_bounded_after_sustain_is_clipped(self):
        first = note(60, 0.1, 0.9)
        first["key_offset_seconds"] = 0.8
        result = engine.merge_channel_notes([first, note(60, 0.5, 0.2)], 1)
        self.assertLessEqual(result[0]["key_offset_seconds"], result[0]["start_seconds"] + result[0]["duration_seconds"])

    def test_invalid_model_numbers_and_channels_never_enter_a_document(self):
        for field, value in [("pitch", True), ("pitch", 128), ("velocity", 0),
                             ("confidence", 1.1), ("start_seconds", float("nan")),
                             ("channels", [2])]:
            candidate = note(60, 0, 0.2)
            candidate[field] = value
            with self.assertRaises(engine.TranscriptionError):
                engine.merge_channel_notes([candidate], 1)

    def test_midi_contains_polyphony_repeated_onsets_and_pedal(self):
        import mido
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "result.mid"
            engine.write_midi(path, [note(40, 0.1, 0.5), note(76, 0.1, 0.3), note(76, 0.5, 0.2)],
                              [{"start_seconds": 0.2, "duration_seconds": 0.4},
                               {"start_seconds": 0.25, "duration_seconds": 0.4}], "piano")
            messages = list(mido.MidiFile(path))
            self.assertEqual([message.note for message in messages if message.type == "note_on"], [40, 76, 76])
            self.assertEqual([message.value for message in messages if message.type == "control_change"], [127, 0])
            self.assertTrue(all(message.time >= 0 for message in messages))

    def fixture(self, directory):
        source = Path(directory) / "stereo.wav"
        samples = np.column_stack([np.full(4800, 0.1, dtype=np.float32), np.full(4800, -0.1, dtype=np.float32)])
        sf.write(source, samples, 48000, subtype="FLOAT")
        return source

    def predictor(self, audio, rate, assets, device, progress, check, work):
        self.assertEqual(rate, 48000)
        self.assertLess(float(np.max(np.abs(audio.sum(axis=1)))), 1e-7)
        progress({"phase": "inference", "percent": 50, "message": "One model window complete"})
        check()
        return {"notes": [note(40, 0.01, 0.06), note(76, 0.01, 0.03)], "pedal_events": [],
                "model": {"name": "fixture"}, "warnings": []}

    def test_end_to_end_preserves_antiphase_stereo_input_and_exports_notes(self):
        with tempfile.TemporaryDirectory() as directory:
            source = self.fixture(directory)
            original = source.read_bytes()
            events = []
            result = engine.transcribe(source, Path(directory) / "job", Path(directory) / "assets", "piano",
                                       progress=events.append, predictor_factory=self.predictor)
            document = json.loads(result.read_text())
            self.assertEqual(document["statistics"]["maximum_simultaneous_notes"], 2)
            self.assertEqual(document["source"]["sha256"], engine.digest(source))
            self.assertEqual(source.read_bytes(), original)
            self.assertTrue(result.with_name("transcript.mid").is_file())
            self.assertEqual(events[-1]["phase"], "complete")

    def test_cancel_never_publishes_partial_manifest_and_same_job_can_resume(self):
        with tempfile.TemporaryDirectory() as directory:
            source = self.fixture(directory)
            cancel = Path(directory) / "cancel"
            job = Path(directory) / "job"
            def stop(event):
                if event["phase"] == "inference":
                    cancel.touch()
            with self.assertRaises(engine.Cancelled):
                engine.transcribe(source, job, Path(directory) / "assets", "piano", progress=stop,
                                  cancel_file=cancel, predictor_factory=self.predictor)
            self.assertFalse((job / "manifest.json").exists())
            cancel.unlink()
            self.assertTrue(engine.transcribe(source, job, Path(directory) / "assets", "piano",
                                            progress=lambda event: None, predictor_factory=self.predictor).exists())

    def test_different_source_or_role_cannot_reuse_window_checkpoints(self):
        with tempfile.TemporaryDirectory() as directory:
            source = self.fixture(directory)
            job = Path(directory) / "job"
            engine.transcribe(source, job, Path(directory) / "assets", "piano", progress=lambda event: None,
                              predictor_factory=self.predictor)
            with self.assertRaisesRegex(engine.TranscriptionError, "changed"):
                engine.transcribe(source, job, Path(directory) / "assets", "strings", progress=lambda event: None,
                                  predictor_factory=self.predictor)

    def test_user_folder_is_never_overwritten(self):
        with tempfile.TemporaryDirectory() as directory:
            source = self.fixture(directory)
            job = Path(directory) / "job"
            job.mkdir()
            protected = job / "important.txt"
            protected.write_text("keep")
            with self.assertRaisesRegex(engine.TranscriptionError, "empty"):
                engine.transcribe(source, job, Path(directory) / "assets", "piano", predictor_factory=self.predictor)
            self.assertEqual(protected.read_text(), "keep")

    def test_mono_is_duplicated_without_changing_original_rate(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "mono.wav"
            sf.write(path, np.linspace(-0.5, 0.5, 400, dtype=np.float32), 4000, subtype="FLOAT")
            samples, rate = engine.read_audio(path, lambda: None)
            self.assertEqual(rate, 4000)
            self.assertEqual(samples.shape, (400, 2))
            self.assertTrue(np.array_equal(samples[:, 0], samples[:, 1]))

    def test_duration_is_checked_before_full_audio_read(self):
        with patch("soundfile.info") as info, patch("soundfile.read") as read:
            info.return_value.duration = 1801
            info.return_value.channels = 2
            with self.assertRaises(engine.TranscriptionError):
                engine.read_audio(Path("long.wav"), lambda: None)
            read.assert_not_called()


if __name__ == "__main__":
    unittest.main()
