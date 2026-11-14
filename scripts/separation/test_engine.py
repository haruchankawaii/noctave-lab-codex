"""Contract/resume tests with a fake predictor; no downloaded neural weights."""
import contextlib
import io
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
import subprocess
import sys

import engine


class Contracts(unittest.TestCase):
    def test_protocol_is_one_json_object_per_line(self):
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            engine.progress_event(engine.emit, "inference", 50, "Separated chunk", chunks_done=1, chunks_total=2)
            result = engine.main(["--assets-dir", "missing-model-assets"])
        rows = [json.loads(line) for line in output.getvalue().splitlines()]
        self.assertEqual(result, 1)
        self.assertEqual(rows[0]["type"], "progress")
        self.assertEqual(rows[1]["type"], "error")

    def test_labels_reject_duplicates_and_path_like_values(self):
        for labels in ([], ["piano", "piano"], ["../../song"], ["residual"]):
            with self.assertRaises(engine.SeparationError):
                engine.validate_labels(labels)

    def test_cli_forwards_explicit_stereo_flags(self):
        with patch.object(engine, "separate", return_value=Path("manifest.json")) as separate, contextlib.redirect_stdout(io.StringIO()):
            result = engine.main(["--input", "song.wav", "--output", "job", "--assets-dir", "assets",
                                  "--stereo-positions", "--max-streams", "5"])
        self.assertEqual(result, 0)
        self.assertTrue(separate.call_args.kwargs["stereo_positions"])
        self.assertEqual(separate.call_args.kwargs["max_streams"], 5)

    def test_stream_budget_rejects_invalid_or_insufficient_limits(self):
        for limit in (0, 3, 6, True, 4.5):
            with self.assertRaises(engine.SeparationError):
                engine.separate("unused.wav", "unused-job", "assets", max_streams=limit)

    def test_job_folder_does_not_overwrite_unrelated_files(self):
        with tempfile.TemporaryDirectory() as temporary:
            folder = Path(temporary)
            original = folder / "original.wav"
            original.write_bytes(b"my file")
            with self.assertRaises(engine.SeparationError):
                engine.claim_job(folder, {"source_sha256": "example"})
            self.assertEqual(original.read_bytes(), b"my file")

    def test_stale_source_settings_refused_before_any_publication(self):
        with tempfile.TemporaryDirectory() as temporary:
            folder = Path(temporary)
            engine.claim_job(folder, {"source_sha256": "first"})
            with self.assertRaises(engine.SeparationError):
                engine.claim_job(folder, {"source_sha256": "second"})
            self.assertFalse((folder / "manifest.json").exists())

    def test_output_link_is_refused(self):
        with tempfile.TemporaryDirectory() as temporary:
            folder = Path(temporary)
            target = folder / "external.txt"
            target.write_text("keep me")
            try:
                (folder / "manifest.json").symlink_to(target)
            except OSError:
                self.skipTest("Symlink permission is unavailable")
            with self.assertRaises(engine.SeparationError):
                engine.safe_child(folder, "manifest.json")

    def test_atomic_json_preserves_unicode_and_leaves_no_temporary(self):
        with tempfile.TemporaryDirectory() as temporary:
            folder = Path(temporary)
            engine.atomic_json(folder / "example.json", {"title": "音楽"})
            self.assertEqual(json.loads((folder / "example.json").read_text()), {"title": "音楽"})
            self.assertFalse((folder / "example.json.tmp").exists())

    def test_short_chunk_grid_always_covers_source(self):
        for frames in (1, 50, 3000, 5000, 22050):
            positions, margin, padded = engine.chunk_positions(frames, 4410)
            self.assertEqual(positions[0], 0)
            self.assertEqual(positions[-1] + 4410, padded)
            self.assertGreaterEqual(padded, frames + margin)

    def test_asset_download_is_verified_before_atomic_publication(self):
        with tempfile.TemporaryDirectory() as temporary:
            folder = Path(temporary)
            content = b"fixed public asset"
            response = io.BytesIO(content)
            response.geturl = lambda: "https://publisher.invalid/model"
            assets = {"model.bin": {"url": response.geturl(), "size": len(content),
                                    "sha256": __import__("hashlib").sha256(content).hexdigest()}}
            events = []
            with patch.object(engine, "ASSETS", assets), patch.object(engine.urllib.request, "urlopen", return_value=response):
                engine.prepare_assets(folder, events.append)
            self.assertEqual((folder / "model.bin").read_bytes(), content)
            self.assertFalse((folder / "model.bin.part").exists())
            self.assertEqual(events[-1]["percent"], 100)

    def test_bad_asset_never_becomes_a_verified_model(self):
        with tempfile.TemporaryDirectory() as temporary:
            folder = Path(temporary)
            response = io.BytesIO(b"bad")
            response.geturl = lambda: "https://publisher.invalid/model"
            assets = {"model.bin": {"url": response.geturl(), "size": 3, "sha256": "0" * 64}}
            with patch.object(engine, "ASSETS", assets), patch.object(engine.urllib.request, "urlopen", return_value=response):
                with self.assertRaises(engine.SeparationError):
                    engine.prepare_assets(folder, lambda _: None)
            self.assertFalse((folder / "model.bin").exists())

    def test_asset_download_resumes_server_validated_byte_range(self):
        with tempfile.TemporaryDirectory() as temporary:
            folder = Path(temporary)
            content = b"published asset bytes"
            (folder / "model.bin.part").write_bytes(content[:5])
            response = io.BytesIO(content[5:])
            response.geturl = lambda: "https://publisher.invalid/model"
            response.status = 206
            response.headers = {"Content-Range": f"bytes 5-{len(content) - 1}/{len(content)}"}
            assets = {"model.bin": {"url": response.geturl(), "size": len(content),
                                    "sha256": __import__("hashlib").sha256(content).hexdigest()}}
            with patch.object(engine, "ASSETS", assets), patch.object(engine.urllib.request, "urlopen", return_value=response) as download:
                engine.prepare_assets(folder, lambda _: None)
            self.assertEqual(download.call_args.args[0].get_header("Range"), "bytes=5-")
            self.assertEqual((folder / "model.bin").read_bytes(), content)

    def test_os_lock_recovers_after_worker_is_force_terminated(self):
        with tempfile.TemporaryDirectory() as temporary:
            folder = Path(temporary)
            code = ('import sys,time; from pathlib import Path; import engine; '
                    'lock=engine.job_lock(Path(sys.argv[1])); lock.__enter__(); '
                    'print("locked",flush=True); time.sleep(30)')
            process = subprocess.Popen([sys.executable, "-c", code, str(folder)],
                                       cwd=Path(engine.__file__).parent, stdout=subprocess.PIPE, text=True,
                                       start_new_session=engine.os.name != "nt")
            try:
                self.assertEqual(process.stdout.readline().strip(), "locked")
                with self.assertRaises(engine.SeparationError):
                    with engine.job_lock(folder):
                        pass
            finally:
                import setup
                setup.terminate_process_tree(process)
                process.stdout.close()
            with engine.job_lock(folder):
                pass

    def test_cuda_float32_keeps_supported_math_fallback_without_changing_cpu_policy(self):
        from collections import namedtuple
        from types import SimpleNamespace
        Configuration = namedtuple("Configuration", "enable_flash enable_math enable_mem_efficient")
        cpu_policy = Configuration(True, True, True)
        module = SimpleNamespace(cuda_config=Configuration(True, False, False), cpu_config=cpu_policy)
        model = SimpleNamespace(modules=lambda: [module, SimpleNamespace()])
        torch_api = SimpleNamespace(backends=SimpleNamespace(
            cuda=SimpleNamespace(matmul=SimpleNamespace(allow_tf32=True)), cudnn=SimpleNamespace(allow_tf32=True)))
        engine.configure_cuda_float32_attention(model, torch_api)
        self.assertEqual(module.cuda_config, Configuration(False, True, True))
        self.assertIs(module.cpu_config, cpu_policy)
        self.assertFalse(torch_api.backends.cuda.matmul.allow_tf32)
        self.assertFalse(torch_api.backends.cudnn.allow_tf32)


class StereoPipeline(unittest.TestCase):
    def setUp(self):
        try:
            import numpy as np
            import soundfile as sf
        except ImportError:
            self.skipTest("Numerical pipeline tests require the separator runtime")
        self.np, self.sf = np, sf
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.folder = Path(self.temporary.name)
        self.source = self.folder / "input.wav"
        grid = np.arange(20000, dtype=np.float32)
        self.samples = np.stack((0.2 * np.sin(grid * 0.04), 0.1 * np.cos(grid * 0.031)), axis=1)
        sf.write(self.source, self.samples, 44100, subtype="FLOAT")
        self.calls = []

    def fake_factory(self, assets, labels, device, threads):
        def predict(chunk):
            self.calls.append(len(chunk))
            return self.np.stack([chunk * coefficient for coefficient in (0.1, 0.2, 0.3, 0.1)[:len(labels)]])
        return predict, {"device": "cpu", "name": "fake-test-predictor", "precision": "float32"}

    def separate(self, name="output", **kwargs):
        return engine.separate(self.source, self.folder / name, self.folder / "assets",
                               progress=kwargs.pop("progress", lambda _: None), chunk_seconds=0.1,
                               predictor_factory=self.fake_factory, **kwargs)

    def test_stereo_gain_length_and_residual_reconstruct_original(self):
        before = engine.digest(self.source)
        events = []
        manifest_path = self.separate(progress=events.append)
        manifest = json.loads(manifest_path.read_text())
        self.assertEqual(manifest["schema_version"], 1)
        self.assertEqual(manifest["frames"], len(self.samples))
        self.assertEqual(manifest["sample_rate"], 44100)
        self.assertEqual(manifest["channels"], 2)
        self.assertEqual(len(manifest["stems"]), 5)
        restored = self.np.zeros_like(self.samples)
        for stem in manifest["stems"]:
            path = manifest_path.parent / stem["file"]
            values, rate = self.sf.read(path, dtype="float32", always_2d=True)
            self.assertEqual(rate, 44100)
            self.assertEqual(values.shape, self.samples.shape)
            self.assertEqual(stem["sha256"], engine.digest(path))
            restored += values
        self.assertLess(float(self.np.max(self.np.abs(restored - self.samples))), 5e-8)
        self.assertEqual(before, engine.digest(self.source))
        inference = [event for event in events if event["phase"] == "inference"]
        self.assertEqual(inference[-1]["percent"], 100)
        self.assertEqual(inference[-1]["chunks_done"], len(self.calls))

    def write_two_position_mix(self):
        np = self.np
        time_grid = np.arange(4 * 44100, dtype=np.float64) / 44100
        left = 0.1 * (np.sin(2 * np.pi * (310 * time_grid + 30 * time_grid ** 2))
                      + 0.22 * np.sin(2 * np.pi * (620 * time_grid + 60 * time_grid ** 2)))
        right = 0.1 * (np.sin(2 * np.pi * (590 * time_grid - 19 * time_grid ** 2))
                       + 0.22 * np.sin(2 * np.pi * (1180 * time_grid - 38 * time_grid ** 2)))
        def pan(values, position):
            angle = (position + 1) * np.pi / 4
            return values[:, None] * np.array([np.cos(angle), np.sin(angle)])
        self.samples = np.asarray(pan(left, -0.7) + pan(right, 0.7), dtype=np.float32)
        self.sf.write(self.source, self.samples, 44100, subtype="FLOAT")

    def category_factory(self, assets, labels, device, threads):
        def predict(chunk):
            self.calls.append(len(chunk))
            return self.np.stack([chunk * (0.8 if label == "flute" else 0.0) for label in labels])
        return predict, {"device": "cpu", "name": "fake-test-predictor", "precision": "float32"}

    def spatial_separate(self, **kwargs):
        return engine.separate(self.source, self.folder / "spatial", self.folder / "assets",
                               progress=kwargs.pop("progress", lambda _: None), chunk_seconds=0.1,
                               predictor_factory=self.category_factory, stereo_positions=True, **kwargs)

    def test_same_category_instances_share_five_stream_budget_and_reconstruct(self):
        self.write_two_position_mix()
        path = self.spatial_separate()
        manifest = json.loads(path.read_text())
        self.assertEqual(manifest["schema_version"], 2)
        estimates = [entry for entry in manifest["stems"] if entry["role"] == "estimate"]
        self.assertEqual(len(estimates), 5)
        instances = [entry for entry in estimates if entry.get("instance_id")]
        self.assertEqual([entry["instance_id"] for entry in instances], ["flute-left-1", "flute-right-2"])
        self.assertEqual([entry["label"] for entry in instances], ["flute", "flute"])
        for entry in instances:
            self.assertEqual(entry["parent"], "flute")
            self.assertEqual(entry["instrument"], "flute")
            self.assertGreater(entry["confidence"], 0.5)
            self.assertAlmostEqual(entry["pan"], -0.7 if entry["spatial_role"] == "left" else 0.7, delta=0.04)
        residual = [entry for entry in manifest["stems"] if entry["role"] == "residual"]
        self.assertEqual(len(residual), 1)
        self.assertFalse(any(key in residual[0] for key in ("instrument", "instance_id", "parent", "pan", "confidence")))
        restored = self.np.zeros_like(self.samples)
        for entry in manifest["stems"]:
            audio, _ = self.sf.read(path.parent / entry["file"], dtype="float32", always_2d=True)
            self.assertEqual(audio.shape, self.samples.shape)
            self.assertEqual(entry["sha256"], engine.digest(path.parent / entry["file"]))
            restored += audio
        self.assertLess(float(self.np.max(self.np.abs(restored - self.samples))), 5e-7)
        report = json.loads((path.parent / "report.json").read_text())
        self.assertEqual(report["spatial"]["identified_streams"], 5)
        self.assertEqual(report["spatial"]["split_categories"], ["flute"])
        self.assertFalse((path.parent / ".spatial-work").exists())

    def test_weak_spatial_evidence_retains_original_category_estimates(self):
        normal_path = self.separate(name="normal")
        spatial_path = self.separate(name="weak-spatial", stereo_positions=True)
        normal = json.loads(normal_path.read_text())
        spatial = json.loads(spatial_path.read_text())
        self.assertEqual(spatial["schema_version"], 2)
        self.assertEqual(len(spatial["stems"]), 5)
        for before, after in zip(normal["stems"], spatial["stems"]):
            self.assertEqual(before["label"], after["label"])
            self.assertNotIn("instance_id", after)
            a, _ = self.sf.read(normal_path.parent / before["file"], dtype="float32", always_2d=True)
            b, _ = self.sf.read(spatial_path.parent / after["file"], dtype="float32", always_2d=True)
            self.np.testing.assert_array_equal(a, b)

    def test_spatial_cancel_resume_keeps_chunks_and_rejects_changed_options(self):
        import spatial
        self.write_two_position_mix()
        cancellation = self.folder / "cancel-spatial"
        def callback(event):
            if event.get("phase") == "spatial" and "Resynthesizing" in event.get("message", ""):
                cancellation.touch()
        with self.assertRaises(engine.Cancelled):
            self.spatial_separate(progress=callback, cancel_file=cancellation)
        calls_after_cancel = len(self.calls)
        self.assertGreater(calls_after_cancel, 0)
        self.assertFalse((self.folder / "spatial" / "manifest.json").exists())
        self.assertFalse((self.folder / "spatial" / ".spatial-work").exists())
        cancellation.unlink()
        with self.assertRaises(engine.SeparationError):
            self.spatial_separate(max_streams=4)
        with self.assertRaises(engine.SeparationError):
            engine.separate(self.source, self.folder / "spatial", self.folder / "assets", chunk_seconds=0.1,
                            predictor_factory=self.category_factory, progress=lambda _: None, stereo_positions=False)
        with patch.object(spatial, "SPATIAL_VERSION", "changed-test-version"):
            with self.assertRaises(engine.SeparationError):
                self.spatial_separate()
        with patch.object(spatial, "SPATIAL_CONFIG", {**spatial.SPATIAL_CONFIG, "min_pan_separation": 0.4}):
            with self.assertRaises(engine.SeparationError):
                self.spatial_separate()
        self.assertEqual(len(self.calls), calls_after_cancel)
        path = self.spatial_separate()
        self.assertEqual(len(self.calls), calls_after_cancel)
        published = json.loads(path.read_text())
        before_samples = {entry["file"]: self.sf.read(path.parent / entry["file"], dtype="float32", always_2d=True)[0]
                          for entry in [published["source"], *published["stems"]]}
        self.spatial_separate()
        resumed = json.loads(path.read_text())
        self.assertEqual([{key: value for key, value in entry.items() if key != "sha256"} for entry in resumed["stems"]],
                         [{key: value for key, value in entry.items() if key != "sha256"} for entry in published["stems"]])
        for filename, expected in before_samples.items():
            actual, _ = self.sf.read(path.parent / filename, dtype="float32", always_2d=True)
            self.np.testing.assert_array_equal(actual, expected)
        self.assertFalse((path.parent / ".spatial-work").exists())

    def test_cancel_then_resume_reuses_committed_chunk(self):
        cancel = self.folder / "cancel"
        def callback(event):
            if event.get("chunks_done") == 1:
                cancel.touch()
        with self.assertRaises(engine.Cancelled):
            self.separate(cancel_file=cancel, progress=callback)
        self.assertEqual(len(self.calls), 1)
        self.assertFalse((self.folder / "output" / "manifest.json").exists())
        cancel.unlink()
        result = self.separate(cancel_file=cancel)
        count = json.loads((result.parent / "progress.json").read_text())["chunks_total"]
        self.assertEqual(len(self.calls), count)
        self.calls.clear()
        self.separate()
        self.assertEqual(self.calls, [])

    def test_corrupt_chunk_refused_without_publishing_manifest(self):
        cancel = self.folder / "cancel"
        def callback(event):
            if event.get("chunks_done") == 1:
                cancel.touch()
        with self.assertRaises(engine.Cancelled):
            self.separate(cancel_file=cancel, progress=callback)
        chunk = self.folder / "output" / ".chunks" / "000000.npz"
        chunk.write_bytes(b"corrupt")
        cancel.unlink()
        with self.assertRaises(engine.SeparationError):
            self.separate()
        self.assertFalse((self.folder / "output" / "manifest.json").exists())

    def test_changed_input_rejects_resume(self):
        self.separate()
        self.sf.write(self.source, self.samples * 0.5, 44100, subtype="FLOAT")
        with self.assertRaises(engine.SeparationError):
            self.separate()

    def test_mono_resampling_keeps_pitch_duration_and_channel_match(self):
        mono = 0.1 * self.np.sin(2 * self.np.pi * 440 * self.np.arange(4800) / 48000)
        self.sf.write(self.source, mono, 48000, subtype="FLOAT")
        manifest_path = self.separate()
        manifest = json.loads(manifest_path.read_text())
        original, _ = self.sf.read(manifest_path.parent / "original.wav", dtype="float32", always_2d=True)
        self.assertEqual(original.shape, (4410, 2))
        self.assertEqual(float(self.np.max(self.np.abs(original[:, 0] - original[:, 1]))), 0)
        peak_bin = int(self.np.argmax(self.np.abs(self.np.fft.rfft(original[:, 0]))))
        self.assertEqual(peak_bin, 44)

    def test_long_recording_is_refused_before_reading_full_audio(self):
        from types import SimpleNamespace
        with patch.object(self.sf, "info", return_value=SimpleNamespace(duration=1801)), patch.object(self.sf, "read") as read:
            with self.assertRaises(engine.SeparationError):
                engine.decode_audio(self.source)
        read.assert_not_called()


if __name__ == "__main__":
    unittest.main()
