"""Spatial evidence/phase/conservation tests; no model downloads or GPU."""
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import numpy as np

import spatial


def pan(signal, position):
    angle = (position + 1) * np.pi / 4
    return signal[:, None] * np.array([np.cos(angle), np.sin(angle)])


def melodies(sample_rate=16000, seconds=4):
    time = np.arange(round(sample_rate * seconds)) / sample_rate
    first = 0.1 * (np.sin(2 * np.pi * (310 * time + 30 * time ** 2))
                   + .22 * np.sin(2 * np.pi * (620 * time + 60 * time ** 2)))
    second = 0.1 * (np.sin(2 * np.pi * (590 * time - 19 * time ** 2))
                    + .22 * np.sin(2 * np.pi * (1180 * time - 38 * time ** 2)))
    return first, second


def fixture(sample_rate=16000, seconds=4):
    first, second = melodies(sample_rate, seconds)
    return (pan(first, -.7) + pan(second, .7)).astype(np.float32), first, second


class SpatialEvidence(unittest.TestCase):
    def test_concurrent_same_timbre_melodies_have_two_supported_pan_groups(self):
        samples, first, second = fixture()
        analysis = spatial.analyze_stereo_instances(samples, 16000)
        self.assertEqual(len(analysis.candidates), 2)
        for expected, candidate in zip([-.7, .7], analysis.candidates):
            self.assertAlmostEqual(candidate.pan, expected, delta=.04)
            self.assertGreater(candidate.overlap_seconds, .2)
            self.assertGreater(candidate.support_seconds, .6)
            self.assertTrue(.5 < candidate.confidence < 1)
            self.assertTrue(candidate.trace)
        split = spatial.split_stereo_instances(samples, 16000, analysis)
        self.assertEqual(len(split.instances), 2)
        for instance, original in zip(split.instances, [first, second]):
            self.assertEqual(instance.audio.shape, samples.shape)
            self.assertTrue(np.isfinite(instance.audio).all())
            channel = 0 if instance.candidate.pan < 0 else 1
            self.assertGreater(np.corrcoef(instance.audio[:, channel], original)[0, 1], .92)
            # Both stereo channels remain present in each estimate.
            self.assertGreater(np.linalg.norm(instance.audio[:, 1 - channel]), .1)
        recovered = split.instances[0].audio + split.instances[1].audio + split.remainder
        np.testing.assert_allclose(recovered, samples, atol=5e-7, rtol=0)
        self.assertGreater(split.report["uncertain_energy"], 0)
        self.assertAlmostEqual(split.report["parent_energy"], np.sum(samples.astype(np.float64) ** 2), places=8)

    def test_bounded_fft_batches_do_not_change_position_evidence_or_boundary_audio(self):
        samples, _, _ = fixture()
        ordinary = spatial.split_stereo_instances(samples, 16000)
        with patch.object(spatial, "_BATCH", 13):
            small = spatial.split_stereo_instances(samples, 16000)
        self.assertEqual(len(small.instances), 2)
        for normal, chunked in zip(ordinary.instances, small.instances):
            self.assertAlmostEqual(normal.candidate.pan, chunked.candidate.pan, places=8)
            np.testing.assert_allclose(normal.audio, chunked.audio, atol=5e-7, rtol=0)
        np.testing.assert_allclose(ordinary.remainder, small.remainder, atol=5e-7, rtol=0)

    def test_swapping_channels_swaps_positions_and_preserves_audio_phase(self):
        samples, _, _ = fixture()
        regular = spatial.split_stereo_instances(samples, 16000)
        swapped = spatial.split_stereo_instances(samples[:, ::-1], 16000)
        self.assertEqual(len(swapped.instances), 2)
        for original, reversed_instance in zip(regular.instances, reversed(swapped.instances)):
            self.assertAlmostEqual(original.candidate.pan, -reversed_instance.candidate.pan, delta=.01)
            np.testing.assert_allclose(original.audio[:, ::-1], reversed_instance.audio, atol=5e-6, rtol=0)

    def test_mono_silence_single_position_and_same_pan_unisons_are_not_invented_instances(self):
        samples, first, second = fixture()
        for signal in [np.zeros_like(samples), np.column_stack([first, first]).astype(np.float32),
                       pan(first + second, -.7).astype(np.float32),
                       pan(first * 2, .3).astype(np.float32)]:
            analysis = spatial.analyze_stereo_instances(signal, 16000)
            self.assertEqual(analysis.candidates, ())
            split = spatial.split_stereo_instances(signal, 16000, analysis)
            self.assertIs(split.remainder, signal)
            self.assertEqual(split.instances, ())

    def test_a_single_source_moving_left_then_right_has_no_concurrent_instances(self):
        first, _ = melodies()
        samples = pan(first, -.7)
        samples[len(first) // 2:] = pan(first, .7)[len(first) // 2:]
        result = spatial.analyze_stereo_instances(samples.astype(np.float32), 16000)
        self.assertEqual(result.candidates, ())
        self.assertIn("concurrent", result.report["reason"])

    def test_diffuse_reverb_or_antiphase_stereo_is_retained_without_confident_split(self):
        rng = np.random.default_rng(132)
        noise = rng.normal(0, .03, (64000, 2)).astype(np.float32)
        first, second = melodies()
        diffuse = np.column_stack([first + .3 * second, np.roll(first, 311) + .3 * np.roll(second, 533)]).astype(np.float32)
        antiphase = np.column_stack([first, -first]).astype(np.float32)
        for samples in [noise, diffuse, antiphase]:
            result = spatial.analyze_stereo_instances(samples, 16000)
            self.assertEqual(result.candidates, ())

    def test_shared_center_audio_stays_in_remainder_when_two_outer_groups_are_supported(self):
        samples, _, _ = fixture()
        time = np.arange(len(samples)) / 16000
        center = .04 * np.sin(2 * np.pi * 950 * time)
        mixed = samples + pan(center, 0).astype(np.float32)
        result = spatial.split_stereo_instances(mixed, 16000)
        self.assertEqual(len(result.instances), 2)
        self.assertGreater(abs(np.corrcoef(result.remainder[:, 0], center)[0, 1]), .4)
        np.testing.assert_allclose(result.instances[0].audio + result.instances[1].audio + result.remainder,
                                   mixed, atol=5e-7, rtol=0)

    def test_shared_exact_frequency_is_not_falsely_resolved_by_its_identical_pan(self):
        first, _ = melodies()
        samples = (pan(first, -.7) + pan(first, .7)).astype(np.float32)
        self.assertEqual(spatial.analyze_stereo_instances(samples, 16000).candidates, ())


class SpatialContracts(unittest.TestCase):
    def test_trace_metadata_is_bounded_for_long_songs_without_changing_support(self):
        samples, _, _ = fixture()
        reference = spatial.analyze_stereo_instances(samples, 16000)
        config = dict(spatial.SPATIAL_CONFIG, max_trace_bins=8)
        with patch.object(spatial, "SPATIAL_CONFIG", config):
            compact = spatial.analyze_stereo_instances(samples, 16000)
        self.assertEqual(len(compact.candidates), 2)
        for original, candidate in zip(reference.candidates, compact.candidates):
            self.assertLessEqual(len(candidate.trace), 8)
            self.assertEqual(candidate.pan, original.pan)
            self.assertEqual(candidate.support_seconds, original.support_seconds)
            self.assertEqual(candidate.overlap_seconds, original.overlap_seconds)
            self.assertAlmostEqual(sum(point["duration_seconds"] for point in candidate.trace), 4.0)
        count, seconds = spatial._trace_grid(44100 * 1800, 44100)
        self.assertEqual(count, 256)
        self.assertEqual(count * seconds, 1800)
        # Worst legal report: all four categories each hold two fully supported
        # traces. No audio-sized long-song fixture is needed to bound its JSON.
        trace = [{"start_seconds": index * seconds, "duration_seconds": seconds,
                  "energy_fraction": 0.12345678901234567} for index in range(count)]
        candidate = {"pan": .7123456789012345, "confidence": .8,
                     "energy_fraction": .4, "support_seconds": 1800,
                     "overlap_seconds": 1800, "pan_spread": .03, "trace": trace}
        category = dict(reference.report, candidates=[candidate, candidate])
        report = {"categories": {label: category for label in ["vocal", "piano", "flute", "strings"]}}
        self.assertLess(len(json.dumps(report, allow_nan=False).encode()), 1024 * 1024)

    def test_global_five_budget_uses_best_category_and_accounts_for_all_audio(self):
        samples, first, _ = fixture()
        labels = ["vocal", "piano", "flute", "strings"]
        mono = np.column_stack([first, first]).astype(np.float32)
        estimates = [mono, samples, samples * .5, mono * .5]
        snapshots = [audio.copy() for audio in estimates]
        progress = []
        streams, remainder, report = spatial.split_streams(estimates, labels, 16000, max_streams=5,
            progress=lambda value, message: progress.append(value))
        self.assertEqual(len(streams), 5)
        self.assertEqual(report["split_categories"], ["piano"])
        self.assertTrue(all(a <= b for a, b in zip(progress, progress[1:])), progress)
        self.assertEqual(progress[-1], 100)
        self.assertEqual([stream["instance_id"] for stream in streams if stream["instance_id"]], ["piano-left-1", "piano-right-2"])
        np.testing.assert_allclose(sum((stream["samples"] for stream in streams), start=remainder.copy()),
                                   sum(estimates), atol=1e-6, rtol=0)
        for before, after in zip(snapshots, estimates):
            np.testing.assert_array_equal(before, after)
        json.dumps(report, allow_nan=False)

    def test_no_extra_budget_never_silently_discards_a_parent(self):
        samples, _, _ = fixture()
        streams, remainder, report = spatial.split_streams([samples], ["flute"], 16000, max_streams=1)
        self.assertEqual(len(streams), 1)
        self.assertIs(streams[0]["samples"], samples)
        self.assertEqual(report["split_categories"], [])
        self.assertTrue(np.all(remainder == 0))

    def test_two_concurrent_positions_on_same_side_have_truthful_roles_and_unique_ids(self):
        first, second = melodies()
        samples = (pan(first, .35) + pan(second, .85)).astype(np.float32)
        streams, remainder, report = spatial.split_streams([samples], ["flute"], 16000, max_streams=2)
        self.assertEqual(len(streams), 2)
        self.assertEqual([stream["spatial_role"] for stream in streams], ["right", "right"])
        self.assertEqual([stream["instance_id"] for stream in streams], ["flute-right-1", "flute-right-2"])
        self.assertTrue(all(stream["pan"] > .1 for stream in streams))
        np.testing.assert_allclose(streams[0]["samples"] + streams[1]["samples"] + remainder,
                                   samples, atol=5e-7, rtol=0)

    def test_callback_cancellation_interrupts_before_publishing_outputs(self):
        samples, _, _ = fixture()
        class Cancelled(RuntimeError):
            pass
        calls = 0
        def cancel():
            nonlocal calls
            calls += 1
            if calls == 2:
                raise Cancelled("cancelled")
        with self.assertRaises(Cancelled):
            spatial.split_streams([samples], ["flute"], 16000, check_cancel=cancel)

    def test_memmap_allocator_and_odd_duration_preserve_length_and_original_samples(self):
        samples, _, _ = fixture()
        samples = samples[:-137]
        with tempfile.TemporaryDirectory() as temporary:
            def allocator(name, shape, dtype):
                return np.memmap(Path(temporary) / f"{name}.raw", mode="w+", dtype=dtype, shape=shape)
            split = spatial.split_stereo_instances(samples, 16000, allocator=allocator)
            self.assertEqual(len(split.instances), 2)
            self.assertIsInstance(split.instances[0].audio, np.memmap)
            self.assertEqual(split.remainder.shape, samples.shape)
            np.testing.assert_allclose(split.instances[0].audio + split.instances[1].audio + split.remainder,
                                       samples, atol=5e-7, rtol=0)
            for value in [instance.audio for instance in split.instances] + [split.remainder]:
                value.flush()
                value._mmap.close()

    def test_invalid_arrays_rates_durations_and_budgets_are_rejected(self):
        for samples, rate in [(np.zeros((10, 1)), 16000), (np.zeros((10, 2), np.int16), 16000),
                              (np.zeros((10, 2)), 0), (np.zeros((0, 2)), 16000),
                              (np.full((20, 2), np.nan), 16000)]:
            with self.assertRaises(ValueError):
                spatial.analyze_stereo_instances(samples, rate)
        samples, _, _ = fixture()
        for budget in [0, 6, True]:
            with self.assertRaises(ValueError):
                spatial.split_streams([samples], ["flute"], 16000, budget)


if __name__ == "__main__":
    unittest.main()
