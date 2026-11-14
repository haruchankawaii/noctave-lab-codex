import contextlib
import io
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

import setup


class RuntimeProtocol(unittest.TestCase):
    def test_asset_worker_progress_is_forwarded_without_premature_complete(self):
        code = 'import json; print(json.dumps({"type":"progress","phase":"assets","percent":42,"message":"Downloading"})); print(json.dumps({"type":"complete","assets_dir":"cache"}))'
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            setup.run([sys.executable, "-c", code], protocol=True)
        rows = [json.loads(line) for line in output.getvalue().splitlines()]
        self.assertEqual(len(rows), 1)
        self.assertEqual(rows[0]["percent"], 42)
        self.assertEqual(rows[0]["type"], "progress")

    def test_cancelled_asset_worker_propagates_cancelled_status(self):
        code = 'import sys; sys.exit(2)'
        with self.assertRaises(setup.Cancelled):
            setup.run([sys.executable, "-c", code], protocol=True)

    def test_running_installer_is_terminated_on_cancel(self):
        with tempfile.TemporaryDirectory() as temporary:
            cancellation = Path(temporary) / "cancel"
            cancellation.touch()
            with self.assertRaises(setup.Cancelled):
                setup.run([sys.executable, "-c", "import time; time.sleep(30)"], cancel_file=cancellation)

    def create_owned_runtime(self, folder):
        runtime = folder / "runtime"
        environment = runtime / "venv" / ("Scripts" if setup.os.name == "nt" else "bin")
        environment.mkdir(parents=True)
        (environment / ("python.exe" if setup.os.name == "nt" else "python")).touch()
        (runtime / "runtime-owner.json").write_text(json.dumps({"owner": "noctave-separation-runtime"}))
        return runtime

    def test_ready_marker_only_appears_after_verified_assets_and_imports(self):
        with tempfile.TemporaryDirectory() as temporary:
            runtime = self.create_owned_runtime(Path(temporary))
            stages = []
            def installed(command, *args, **kwargs):
                self.assertFalse((runtime / "ready.json").exists())
                stages.append(command)
            with patch.object(setup, "run", side_effect=installed), contextlib.redirect_stdout(io.StringIO()):
                setup.setup_runtime(runtime)
            ready = json.loads((runtime / "ready.json").read_text())
            self.assertEqual(ready["owner"], "noctave-separation-runtime")
            self.assertEqual(ready["checkpoint_sha256"], setup.ASSETS["mega53.ckpt"]["sha256"])
            self.assertIn("--prepare-assets", stages[-2])
            self.assertIn("-c", stages[-1])

    def test_failed_asset_setup_removes_previous_ready_claim(self):
        with tempfile.TemporaryDirectory() as temporary:
            runtime = self.create_owned_runtime(Path(temporary))
            (runtime / "ready.json").write_text("{}")
            def fail_assets(command, *args, **kwargs):
                if "--prepare-assets" in command:
                    raise setup.SeparationError("Asset verification failed")
            with patch.object(setup, "run", side_effect=fail_assets), contextlib.redirect_stdout(io.StringIO()):
                with self.assertRaises(setup.SeparationError):
                    setup.setup_runtime(runtime)
            self.assertFalse((runtime / "ready.json").exists())


if __name__ == "__main__":
    unittest.main()
