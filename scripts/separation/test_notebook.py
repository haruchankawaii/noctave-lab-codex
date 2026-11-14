"""Self-contained Colab source, duplicate-category preview and ZIP contract tests."""
import ast
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
from types import ModuleType, SimpleNamespace
import unittest
from unittest.mock import patch
import zipfile

import engine
from sync_notebook import NOTEBOOK, PAYLOAD_FILES, ROOT


class NotebookCells:
    @classmethod
    def setUpClass(cls):
        cls.notebook = json.loads(NOTEBOOK.read_text(encoding="utf-8"))

    def source(self, index):
        return "".join(self.notebook["cells"][index]["source"])


class NotebookSource(NotebookCells, unittest.TestCase):
    def test_every_code_cell_compiles_and_has_no_stored_outputs(self):
        self.assertEqual(self.notebook["nbformat"], 4)
        for index, cell in enumerate(self.notebook["cells"]):
            if cell["cell_type"] == "code":
                compile("".join(cell["source"]), f"colab-cell-{index}", "exec")
                self.assertIsNone(cell.get("execution_count"))
                self.assertEqual(cell.get("outputs"), [])

    def test_embedded_sources_and_checksums_match_local_shared_engine(self):
        assignments = ast.parse(self.source(4)).body[:2]
        files, hashes = [ast.literal_eval(node.value) for node in assignments]
        self.assertEqual(set(files), set(PAYLOAD_FILES))
        self.assertEqual(set(hashes), set(files))
        for relative, content in files.items():
            local = (ROOT / "scripts" / "separation" / relative).read_text(encoding="utf-8")
            self.assertEqual(content, local, relative)
            self.assertEqual(hashlib.sha256(content.encode()).hexdigest(), hashes[relative], relative)

    def test_embedded_bootstrap_runs_outside_repository_without_network(self):
        with tempfile.TemporaryDirectory() as temporary:
            bootstrap = Path(temporary) / "bootstrap.py"
            bootstrap.write_text(self.source(4) + "\nimport engine, spatial\n"
                                 + "assert Path(engine.__file__).parent == CODE_DIR\n"
                                 + "assert Path(spatial.__file__).parent == CODE_DIR\n", encoding="utf-8")
            result = subprocess.run([sys.executable, "-I", str(bootstrap)], cwd=temporary,
                                    capture_output=True, text=True, check=False)
            self.assertEqual(result.returncode, 0, result.stderr)
            code = Path(temporary) / "noctave-separation" / "code"
            for relative in PAYLOAD_FILES:
                self.assertTrue((code / relative).is_file(), relative)

    def test_flags_and_engine_identity_are_part_of_notebook_job_settings(self):
        source = self.source(6)
        assignments = ast.parse(source).body
        settings = next(node for node in assignments if isinstance(node, ast.Assign)
                        and isinstance(node.targets[0], ast.Name) and node.targets[0].id == "settings_digest")
        keys = {key.value for node in ast.walk(settings) if isinstance(node, ast.Dict)
                for key in node.keys if isinstance(key, ast.Constant)}
        self.assertTrue({"stereo_positions", "max_streams", "engine_version", "spatial_source_sha256"} <= keys)
        separate_call = next(node for node in ast.walk(ast.parse(self.source(8)))
                             if isinstance(node, ast.Call) and isinstance(node.func, ast.Name)
                             and node.func.id == "separate")
        self.assertTrue({"stereo_positions", "max_streams"} <= {keyword.arg for keyword in separate_call.keywords})


class PortableNotebookResults(NotebookCells, unittest.TestCase):
    def setUp(self):
        try:
            import numpy as np
            import soundfile as sf
        except ImportError:
            self.skipTest("Result contract tests require the separator runtime")
        self.np, self.sf = np, sf
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.folder = Path(self.temporary.name)
        self.job = self.folder / "job"
        self.job.mkdir()
        self.manifest_path = self.job / "manifest.json"

    def write_bundle(self, schema=2):
        samples = self.np.column_stack((self.np.linspace(-0.1, 0.1, 4410), self.np.linspace(0.2, -0.2, 4410))).astype("float32")
        records = []
        specs = [("original", "original.wav", 1.0), ("flute", "raw-flute-1.wav", 0.2),
                 ("flute", "raw-flute-2.wav", 0.3), ("residual", "raw-residual.wav", 0.5)]
        for index, (label, filename, gain) in enumerate(specs):
            path = self.job / filename
            self.sf.write(path, samples * gain, 44100, subtype="FLOAT")
            record = {"label": label, "file": filename, "sha256": engine.digest(path),
                      "role": "original" if index == 0 else "residual" if label == "residual" else "estimate"}
            if label == "flute":
                side = "left" if index == 1 else "right"
                record.update(instance_id=f"flute-{side}-{index}", instrument="flute", parent="flute",
                              spatial_role=side, pan=-0.7 if index == 1 else 0.7, confidence=0.8,
                              display_name=f"Flute {side.title()} {index}")
            records.append(record)
        manifest = {"schema_version": schema, "sample_rate": 44100, "channels": 2, "frames": 4410,
                    "source": records[0], "stems": records[1:]}
        self.manifest_path.write_text(json.dumps(manifest), encoding="utf-8")
        (self.job / "report.json").write_text("{}", encoding="utf-8")
        return samples

    def test_schema2_export_preserves_both_same_category_files_and_excludes_scratch(self):
        self.write_bundle()
        (self.job / ".chunks").mkdir()
        (self.job / ".chunks" / "checkpoint.npz").write_bytes(b"not portable")
        downloads = []
        colab = ModuleType("google.colab")
        colab.files = SimpleNamespace(download=downloads.append)
        google = ModuleType("google")
        google.colab = colab
        namespace = {"MANIFEST_PATH": self.manifest_path, "JOB_DIR": self.job, "file_sha256": engine.digest}
        with patch.dict(sys.modules, {"google": google, "google.colab": colab}):
            exec(compile(self.source(12), "colab-export", "exec"), namespace)
        self.assertEqual(len(downloads), 1)
        with zipfile.ZipFile(downloads[0]) as archive:
            self.assertEqual(set(archive.namelist()), {"manifest.json", "original.wav", "raw-flute-1.wav",
                                                      "raw-flute-2.wav", "raw-residual.wav", "report.json"})
            self.assertEqual(json.loads(archive.read("manifest.json"))["schema_version"], 2)

    def test_preview_chooses_instance_id_without_collapsing_duplicate_category(self):
        samples = self.write_bundle()
        captures = []
        display = ModuleType("IPython.display")
        display.Audio = lambda data, **kwargs: (data, kwargs)
        display.display = captures.append
        namespace = {"MANIFEST_PATH": self.manifest_path}
        source = self.source(10).replace('PREVIEW_STREAM = "piano"', 'PREVIEW_STREAM = "flute-right-2"')
        with patch.dict(sys.modules, {"IPython.display": display}):
            exec(compile(source, "colab-preview", "exec"), namespace)
        self.assertEqual(len(captures), 1)
        self.np.testing.assert_array_equal(captures[0][0], (samples * 0.3).T)
        self.assertEqual(captures[0][1], {"rate": 44100, "normalize": False})


if __name__ == "__main__":
    unittest.main()
