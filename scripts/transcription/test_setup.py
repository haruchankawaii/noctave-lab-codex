import contextlib
import importlib.util
import io
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import Mock, patch

import setup


class RuntimeSetup(unittest.TestCase):
    def create_runtime(self, folder, owner="noctave-separation-runtime"):
        runtime = folder / "runtime"
        environment = runtime / "venv" / ("Scripts" if setup.os.name == "nt" else "bin")
        environment.mkdir(parents=True)
        (environment / ("python.exe" if setup.os.name == "nt" else "python")).touch()
        (runtime / "runtime-owner.json").write_text(json.dumps({"owner": owner}))
        return runtime

    def test_setup_reuses_torch_and_leaves_separation_ready_unchanged(self):
        with tempfile.TemporaryDirectory() as temporary:
            runtime = self.create_runtime(Path(temporary))
            ready = runtime / "ready.json"
            ready.write_bytes(b"existing separation claim")
            commands = []
            def installed(command, *args, **kwargs):
                self.assertFalse((runtime / "transcription-ready.json").exists())
                commands.append(command)
            with patch.object(setup, "probe_torch", return_value={"version": "2.6.0+cpu", "cuda_build": False}), \
                 patch.object(setup, "run", side_effect=installed), contextlib.redirect_stdout(io.StringIO()):
                setup.setup_runtime(runtime, device="cuda")
            transcription = json.loads((runtime / "transcription-ready.json").read_text())
            self.assertEqual(ready.read_bytes(), b"existing separation claim")
            self.assertEqual(transcription["device"], "cpu")
            self.assertEqual(transcription["requested_device"], "cuda")
            self.assertEqual(transcription["engine_version"], "1.0.0")
            self.assertTrue(transcription["model_sha256"])
            self.assertTrue(any("--prepare-assets" in command for command in commands))
            self.assertFalse(any(any("torch==" in value for value in command) for command in commands))

    def test_standalone_midi_owner_is_supported_without_separation_assets(self):
        with tempfile.TemporaryDirectory() as temporary:
            runtime = self.create_runtime(Path(temporary), "noctave-transcription-runtime")
            commands = []
            with patch.object(setup, "probe_torch", side_effect=[None, {"version": "2.6.0+cpu", "cuda_build": False}]), \
                 patch.object(setup, "run", side_effect=lambda command, *args, **kwargs: commands.append(command)), \
                 contextlib.redirect_stdout(io.StringIO()):
                setup.setup_runtime(runtime)
            self.assertTrue(any("torch==2.6.0+cpu" in command for command in commands))
            self.assertFalse((runtime / "ready.json").exists())
            self.assertFalse((runtime / "assets").exists())
            self.assertEqual(json.loads((runtime / "runtime-owner.json").read_text())["owner"], "noctave-separation-runtime")

    def test_fresh_midi_runtime_is_accepted_by_the_existing_separation_installer(self):
        with tempfile.TemporaryDirectory() as temporary:
            runtime = Path(temporary) / "shared-runtime"
            def create_environment(environment):
                executable = environment / ("Scripts/python.exe" if setup.os.name == "nt" else "bin/python")
                executable.parent.mkdir(parents=True)
                executable.touch()
            builder = Mock()
            builder.create.side_effect = create_environment
            with patch.object(setup.venv, "EnvBuilder", return_value=builder), \
                 patch.object(setup, "probe_torch", return_value={"version": "2.6.0+cpu", "cuda_build": False}), \
                 patch.object(setup, "run"), contextlib.redirect_stdout(io.StringIO()):
                setup.setup_runtime(runtime)
            self.assertEqual(json.loads((runtime / "runtime-owner.json").read_text())["owner"], "noctave-separation-runtime")
            self.assertFalse((runtime / "ready.json").exists())
            self.assertFalse((runtime / "assets").exists())
            transcription_ready = (runtime / "transcription-ready.json").read_bytes()
            # Import by absolute location, explicitly binding the separator's
            # engine only while loading its setup module. Both tools have an
            # engine.py; test discovery must not accidentally mix their APIs.
            separator_root = Path(setup.__file__).resolve().parent.parent / "separation"
            engine_spec = importlib.util.spec_from_file_location("_separator_integration_engine", separator_root / "engine.py")
            separator_engine = importlib.util.module_from_spec(engine_spec)
            engine_spec.loader.exec_module(separator_engine)
            setup_spec = importlib.util.spec_from_file_location("_separator_integration_setup", separator_root / "setup.py")
            separator_setup = importlib.util.module_from_spec(setup_spec)
            with patch.dict(sys.modules, {"engine": separator_engine}):
                setup_spec.loader.exec_module(separator_setup)
            with patch.object(separator_setup, "run") as installer, contextlib.redirect_stdout(io.StringIO()):
                separator_setup.setup_runtime(runtime)
            self.assertTrue(installer.called)
            self.assertEqual(json.loads((runtime / "ready.json").read_text())["owner"], "noctave-separation-runtime")
            self.assertEqual((runtime / "transcription-ready.json").read_bytes(), transcription_ready)

    def test_failed_asset_setup_removes_only_transcription_ready_claim(self):
        with tempfile.TemporaryDirectory() as temporary:
            runtime = self.create_runtime(Path(temporary))
            (runtime / "ready.json").write_text("preserved")
            (runtime / "transcription-ready.json").write_text("stale")
            def fail_assets(command, *args, **kwargs):
                if "--prepare-assets" in command:
                    raise setup.SetupError("Bad model")
            with patch.object(setup, "probe_torch", return_value={"version": "2.6.0+cpu", "cuda_build": False}), \
                 patch.object(setup, "run", side_effect=fail_assets), contextlib.redirect_stdout(io.StringIO()):
                with self.assertRaisesRegex(setup.SetupError, "Bad model"):
                    setup.setup_runtime(runtime)
            self.assertFalse((runtime / "transcription-ready.json").exists())
            self.assertEqual((runtime / "ready.json").read_text(), "preserved")

    def test_existing_older_torch_is_not_silently_replaced(self):
        with tempfile.TemporaryDirectory() as temporary:
            runtime = self.create_runtime(Path(temporary))
            with patch.object(setup, "probe_torch", return_value={"version": "2.5.0", "cuda_build": False}), \
                 patch.object(setup, "run") as installer, contextlib.redirect_stdout(io.StringIO()):
                with self.assertRaisesRegex(setup.SetupError, "preserved"):
                    setup.setup_runtime(runtime)
                installer.assert_not_called()

    def test_unowned_or_other_application_directory_is_preserved(self):
        with tempfile.TemporaryDirectory() as temporary:
            runtime = self.create_runtime(Path(temporary), "someone-else")
            with self.assertRaisesRegex(setup.SetupError, "another application"):
                setup.setup_runtime(runtime)
            self.assertTrue((runtime / "runtime-owner.json").exists())
            unowned = Path(temporary) / "unowned"
            unowned.mkdir()
            (unowned / "user-file").write_text("keep")
            with self.assertRaisesRegex(setup.SetupError, "empty or owned"):
                setup.setup_runtime(unowned)
            self.assertEqual((unowned / "user-file").read_text(), "keep")

    def test_asset_progress_is_forwarded_without_early_complete(self):
        code = 'import json; print(json.dumps({"type":"progress","phase":"assets","percent":42})); print(json.dumps({"type":"complete"}))'
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            setup.run([sys.executable, "-c", code], protocol=True)
        events = [json.loads(line) for line in output.getvalue().splitlines()]
        self.assertEqual(len(events), 1)
        self.assertEqual(events[0]["percent"], 42)

    def test_cancel_before_installer_launch_does_not_create_child(self):
        with tempfile.TemporaryDirectory() as temporary:
            cancel = Path(temporary) / "cancel"
            cancel.touch()
            with patch.object(setup.subprocess, "Popen") as launcher:
                with self.assertRaises(setup.Cancelled):
                    setup.run([sys.executable, "-c", "import time; time.sleep(30)"], cancel_file=cancel)
                launcher.assert_not_called()

    def test_asset_worker_cancel_status_is_preserved(self):
        with self.assertRaises(setup.Cancelled):
            setup.run([sys.executable, "-c", "import sys; sys.exit(2)"], protocol=True)

    def test_running_installer_tree_is_terminated_on_cancel(self):
        with tempfile.TemporaryDirectory() as temporary:
            cancel = Path(temporary) / "cancel"
            import threading
            timer = threading.Timer(0.2, cancel.touch)
            timer.start()
            try:
                with self.assertRaises(setup.Cancelled):
                    setup.run([sys.executable, "-c", "import time; time.sleep(30)"], cancel_file=cancel)
            finally:
                timer.cancel()
                timer.join()


if __name__ == "__main__":
    unittest.main()
