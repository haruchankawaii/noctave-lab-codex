import hashlib
import importlib.util
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import numpy as np

import piano


def arrays(frames=1001, value=0.0):
    return {key: np.full((frames, dim), value, np.float32) for key, dim in piano.OUTPUT_DIMS.items()}


class PianoAdapter(unittest.TestCase):
    def run_fixture(self, audio, folder, predictor, progress=lambda event: None, check_cancel=lambda: None):
        with patch.object(piano, "_verify_checkpoint", return_value=folder / "verified.pth"), \
             patch.object(piano, "_runtime_info", return_value=("cpu", "2.6.0+cpu")), \
             patch.object(piano, "_load_model", return_value=(object(), "cpu", "2.6.0+cpu")) as loader, \
             patch.object(piano, "_predict", side_effect=predictor) as inference, \
             patch.object(piano, "_decode_output", side_effect=lambda value, duration, channels: ([{
                 "start_seconds": 0.1, "duration_seconds": 0.2, "pitch": 60,
                 "velocity": 0.7, "confidence": 0.9, "channels": channels}], [])):
            result = piano.transcribe(audio, 16000, folder, "auto", progress, check_cancel, folder)
            return result, loader.call_count, inference.call_count

    def test_opposite_phase_stereo_is_not_collapsed_to_silence(self):
        with tempfile.TemporaryDirectory() as temporary:
            folder = Path(temporary)
            signal = (0.1 * np.sin(np.arange(8000) * 0.1)).astype(np.float32)
            audio = np.column_stack((signal, -signal))
            observed = []
            def predictor(model, samples, device):
                observed.append(samples.copy())
                return arrays()
            result, loaded, inferred = self.run_fixture(audio, folder, predictor)
            self.assertEqual((loaded, inferred), (1, 2))
            np.testing.assert_array_equal(observed[0][:len(signal)], signal)
            np.testing.assert_array_equal(observed[1][:len(signal)], -signal)
            self.assertEqual([note["channels"] for note in result["notes"]], [[0], [1]])
            self.assertEqual(result["model"]["stereo_method"], "independent left/right inference")

    def test_identical_channels_are_inferred_once_and_cache_reuses_verified_window(self):
        with tempfile.TemporaryDirectory() as temporary:
            folder = Path(temporary)
            signal = np.full(8000, 0.1, np.float32)
            audio = np.column_stack((signal, signal))
            result, loaded, inferred = self.run_fixture(audio, folder, lambda *args: arrays())
            self.assertEqual((loaded, inferred), (1, 1))
            self.assertEqual(result["notes"][0]["channels"], [0, 1])
            resumed, loaded, inferred = self.run_fixture(audio, folder, lambda *args: self.fail("Cache not reused"))
            self.assertEqual((loaded, inferred), (0, 0))
            self.assertEqual(resumed["model"]["reused_windows"], 1)
            self.assertEqual(resumed["model"]["torch_version"], "2.6.0+cpu")

    def test_changed_input_or_corrupt_cache_runs_inference_again(self):
        with tempfile.TemporaryDirectory() as temporary:
            folder = Path(temporary)
            audio = np.ones((8000, 2), np.float32) * 0.1
            self.run_fixture(audio, folder, lambda *args: arrays())
            cached = next(folder.glob("*.npz"))
            cached.write_bytes(b"corrupt")
            _, _, count = self.run_fixture(audio, folder, lambda *args: arrays())
            self.assertEqual(count, 1)
            _, _, count = self.run_fixture(audio * 0.5, folder, lambda *args: arrays())
            self.assertEqual(count, 1)

    def test_cancelled_stereo_job_keeps_only_complete_model_windows(self):
        with tempfile.TemporaryDirectory() as temporary:
            folder = Path(temporary)
            audio = np.column_stack((np.full(8000, 0.1, np.float32), np.full(8000, -0.1, np.float32)))
            stopped = [False]
            def progress(event):
                if event["phase"] == "inference":
                    stopped[0] = True
            def cancellation():
                if stopped[0]:
                    raise InterruptedError("cancelled")
            with self.assertRaises(InterruptedError):
                self.run_fixture(audio, folder, lambda *args: arrays(), progress, cancellation)
            self.assertEqual(len(list(folder.glob("*.npz"))), 1)
            self.assertEqual(len(list(folder.glob("*.npz.json"))), 1)
            self.assertFalse(list(folder.glob("*.partial")))
            resumed, _, inferred = self.run_fixture(audio, folder, lambda *args: arrays())
            self.assertEqual(inferred, 1)
            self.assertEqual(resumed["model"]["reused_windows"], 1)

    def test_overlapping_windows_use_interior_context_and_trim_padding(self):
        result = piano._deframe([arrays(value=0.2), arrays(value=0.4), arrays(value=0.6)], 15.0)
        output = result["frame_output"]
        self.assertEqual(output.shape, (1501, 88))
        np.testing.assert_array_equal(output[:750], np.full((750, 88), 0.2, np.float32))
        np.testing.assert_array_equal(output[750:1250], np.full((500, 88), 0.4, np.float32))
        np.testing.assert_array_equal(output[1250:], np.full((251, 88), 0.6, np.float32))

    def test_decoding_retains_high_low_keys_polyphony_repeated_attacks_and_pedal_release(self):
        output = arrays(frames=101, value=0.9)
        events = [
            {"onset_time": 0.0, "offset_time": 0.2, "midi_note": 21, "velocity": 20},
            {"onset_time": 0.0, "offset_time": 0.2, "midi_note": 108, "velocity": 110},
            {"onset_time": 0.3, "offset_time": 0.45, "midi_note": 60, "velocity": 70},
            {"onset_time": 0.6, "offset_time": 0.7, "midi_note": 60, "velocity": 80},
        ]
        with patch.object(piano, "_postprocess", return_value=(events, [{"onset_time": 0.25, "offset_time": 0.85}])):
            notes, pedals = piano._decode_output(output, 1.0, [0])
        self.assertEqual([note["pitch"] for note in notes], [21, 108, 60, 60])
        self.assertEqual(notes[0]["velocity"], 20 / 127)
        self.assertAlmostEqual(notes[2]["duration_seconds"], 0.295)
        self.assertAlmostEqual(notes[3]["duration_seconds"], 0.25)
        self.assertEqual(notes[2]["key_offset_seconds"], 0.45)
        self.assertEqual(pedals[0]["channels"], [0])

    def test_pitch_specific_weak_attack_is_not_promoted_by_another_key(self):
        output = arrays(frames=101, value=0.9)
        output["reg_onset_output"][:, 60 - 21] = 0.1
        event = {"onset_time": 0.2, "offset_time": 0.4, "midi_note": 60, "velocity": 80}
        with patch.object(piano, "_postprocess", return_value=([event], [])):
            notes, _ = piano._decode_output(output, 1.0, [0])
        self.assertFalse(notes)

    @unittest.skipUnless(importlib.util.find_spec("piano_transcription_inference"), "Install the pinned inference dependency")
    def test_publisher_acquires_delayed_keys_without_mutating_probabilities_or_onset_timing(self):
        for start, pitches in [(30, [(40, .9), (88, .14)]), (0, [(76, .7)])]:
            with self.subTest(start=start):
                output = arrays(frames=201)
                for pitch, level in pitches:
                    index = pitch - 21
                    output["reg_onset_output"][start, index] = .8
                    output["frame_output"][start + 3:start + 40, index] = level
                    output["velocity_output"][:, index] = .5
                original = {key: value.tobytes() for key, value in output.items()}
                for value in output.values():
                    value.flags.writeable = False
                # Actual publisher VAD, with only our acquisition adaptation
                # disabled, loses these onsets before the adapter sees a note.
                with patch.object(piano, "_onset_acquisition_frames",
                                  side_effect=lambda value: value["frame_output"].copy()):
                    before, _ = piano._decode_output(output, 2.0, [0])
                self.assertEqual(before, [])
                notes, _ = piano._decode_output(output, 2.0, [0])
                self.assertEqual(sorted(note["pitch"] for note in notes), sorted(p for p, _ in pitches))
                self.assertTrue(all(abs(note["start_seconds"] - start / 100) < .005 for note in notes))
                self.assertTrue(all(note["duration_seconds"] > .35 for note in notes))
                self.assertEqual({key: value.tobytes() for key, value in output.items()}, original)
                self.assertEqual((piano.ONSET_THRESHOLD, piano.FRAME_THRESHOLD), (.30, .10))

    @unittest.skipUnless(importlib.util.find_spec("piano_transcription_inference"), "Install the pinned inference dependency")
    def test_acquisition_requires_same_pitch_sustained_support_within_the_bounded_window(self):
        for case in ("other_pitch_activity", "isolated_spike", "late_activity", "other_pitch_onset",
                     "weak_attack", "source_end"):
            with self.subTest(case=case):
                output = arrays(frames=201)
                index = 76 - 21
                output["reg_onset_output"][30, index] = .8
                output["velocity_output"][:, :] = .5
                if case == "other_pitch_activity":
                    output["frame_output"][33:70, 64 - 21] = .8
                elif case == "isolated_spike":
                    output["frame_output"][33, index] = .8
                elif case == "late_activity":
                    output["frame_output"][36:70, index] = .8
                elif case == "other_pitch_onset":
                    output["reg_onset_output"][30, index] = 0
                    output["reg_onset_output"][30, 64 - 21] = .8
                    output["frame_output"][33:70, index] = .8
                elif case == "weak_attack":
                    output["reg_onset_output"][30, index] = .35
                    output["frame_output"][33:70, index] = .14
                else:
                    output["reg_onset_output"][30, index] = 0
                    output["reg_onset_output"][196, index] = .8
                    output["frame_output"][199:, index] = .8
                notes, _ = piano._decode_output(output, 2.0, [0])
                self.assertEqual(notes, [])

    @unittest.skipUnless(importlib.util.find_spec("piano_transcription_inference"), "Install the pinned inference dependency")
    def test_acquisition_never_bridges_another_attack_or_invents_attacks_in_vibrato(self):
        output = arrays(frames=201)
        index = 76 - 21
        output["reg_onset_output"][[30, 33], index] = .8
        output["frame_output"][36:70, index] = .8
        output["velocity_output"][:, :] = .5
        notes, _ = piano._decode_output(output, 2.0, [0])
        self.assertEqual(len(notes), 1)
        self.assertAlmostEqual(notes[0]["start_seconds"], .33, places=5)
        output = arrays(frames=201)
        output["reg_onset_output"][[30, 50], index] = .8
        output["frame_output"][33:48, index] = .8
        output["frame_output"][53:90, index] = .8
        output["velocity_output"][:, :] = .5
        notes, _ = piano._decode_output(output, 2.0, [0])
        self.assertEqual(len(notes), 2)
        self.assertAlmostEqual(notes[0]["start_seconds"], .3, places=5)
        self.assertAlmostEqual(notes[1]["start_seconds"], .5, places=5)
        self.assertLess(notes[0]["start_seconds"] + notes[0]["duration_seconds"], notes[1]["start_seconds"])
        output = arrays(frames=201)
        output["reg_onset_output"][30, index] = .8
        output["frame_output"][29:100, index] = .7 * (1 + .2 * np.sin(np.arange(71)))
        output["velocity_output"][:, :] = .5
        notes, _ = piano._decode_output(output, 2.0, [0])
        self.assertEqual(len(notes), 1)

    @unittest.skipUnless(importlib.util.find_spec("piano_transcription_inference"), "Install the pinned inference dependency")
    def test_publisher_decoder_retains_zero_onset_all_keys_and_repeated_attack(self):
        output = arrays(frames=101)
        output["reg_onset_output"][0, :] = 0.9
        output["reg_onset_output"][50, 60 - 21] = 0.9
        output["frame_output"][:80, :] = 0.9
        output["velocity_output"][:, :] = 0.5
        notes, _ = piano._decode_output(output, 1.0, [0, 1])
        at_start = [note for note in notes if abs(note["start_seconds"]) < 0.001]
        self.assertEqual(len(at_start), 88)
        self.assertEqual([note["pitch"] for note in at_start], list(range(21, 109)))
        repeated = [note for note in notes if note["pitch"] == 60]
        self.assertEqual(len(repeated), 2)
        self.assertAlmostEqual(repeated[1]["start_seconds"], 0.5, places=5)
        self.assertLess(repeated[0]["start_seconds"] + repeated[0]["duration_seconds"], repeated[1]["start_seconds"])

    def test_verified_checkpoint_is_required_before_loading_model(self):
        with tempfile.TemporaryDirectory() as temporary:
            folder = Path(temporary)
            checkpoint = folder / piano.CHECKPOINT
            checkpoint.write_bytes(b"test-checkpoint")
            with patch.object(piano, "CHECKPOINT_SIZE", checkpoint.stat().st_size), \
                 patch.object(piano, "CHECKPOINT_SHA256", hashlib.sha256(checkpoint.read_bytes()).hexdigest()):
                self.assertEqual(piano._verify_checkpoint(folder, lambda: None), checkpoint.resolve())
                checkpoint.write_bytes(b"wrong----------")
                with self.assertRaisesRegex(ValueError, "checksum"):
                    piano._verify_checkpoint(folder, lambda: None)

    @unittest.skipUnless(importlib.util.find_spec("piano_transcription_inference"), "Install the pinned inference dependency")
    def test_publisher_quiet_upper_key_over_bass_survives_pitch_specific_sustained_support(self):
        output = arrays(frames=101)
        for pitch, level, onset in [(40, .90, .90), (88, .15, .60)]:
            index = pitch - 21
            output["frame_output"][20:80, index] = level
            output["reg_onset_output"][20, index] = onset
            output["reg_offset_output"][80, index] = .90
            output["velocity_output"][:, index] = .40
        published, _ = piano._postprocess(output)
        self.assertEqual([event["midi_note"] for event in published], [40, 88])
        notes, _ = piano._decode_output(output, 1.0, [0])
        self.assertEqual([note["pitch"] for note in notes], [40, 88])
        self.assertTrue(all(abs(note["start_seconds"] - .2) < .001 for note in notes))
        self.assertTrue(all(note["duration_seconds"] > .59 for note in notes))

    @unittest.skipUnless(importlib.util.find_spec("piano_transcription_inference"), "Install the pinned inference dependency")
    def test_weak_frame_leakage_and_brief_frame_spikes_are_not_promoted(self):
        output = arrays(frames=101)
        # A quiet ambiguous partial below the new onset requirement stays out.
        index = 76 - 21
        output["frame_output"][20:80, index] = .15
        output["reg_onset_output"][20, index] = .40
        output["reg_offset_output"][80, index] = .90
        output["velocity_output"][:, index] = .40
        # A stronger onset with only three supported frames is also insufficient.
        index = 88 - 21
        output["frame_output"][20:23, index] = .15
        output["reg_onset_output"][20, index] = .60
        output["reg_offset_output"][23, index] = .90
        output["velocity_output"][:, index] = .40
        published, _ = piano._postprocess(output)
        self.assertTrue(any(event["midi_note"] == 76 for event in published))
        notes, _ = piano._decode_output(output, 1.0, [0])
        self.assertEqual(notes, [])

    def test_nonfinite_or_wrong_shape_input_is_rejected(self):
        with tempfile.TemporaryDirectory() as temporary:
            for audio in [np.zeros((10, 1), np.float32), np.full((10, 2), np.nan, np.float32)]:
                with self.assertRaises(ValueError):
                    piano.transcribe(audio, 16000, temporary, "cpu", lambda event: None, lambda: None, temporary)


if __name__ == "__main__":
    unittest.main()
