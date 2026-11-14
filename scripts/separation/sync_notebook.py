"""Refresh the self-contained Colab payload from the checked-in local engine."""
from __future__ import annotations

import ast
import hashlib
import json
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
NOTEBOOK = ROOT / "notebooks" / "Noctave_Audio_Separation_Colab.ipynb"
PAYLOAD_FILES = (
    "engine.py", "spatial.py", "models/__init__.py", "models/bs_roformer/__init__.py",
    "models/bs_roformer/attend.py", "models/bs_roformer/bs_roformer.py", "models/LICENSE", "requirements.txt",
)


def refresh():
    notebook = json.loads(NOTEBOOK.read_text(encoding="utf-8"))
    cell = notebook["cells"][4]
    source = "".join(cell["source"])
    assignments = ast.parse(source).body[:2]
    if [node.targets[0].id for node in assignments] != ["ENGINE_FILES", "ENGINE_SHA256"]:
        raise RuntimeError("Colab engine payload cell layout changed.")
    trailing = "\n".join(source.splitlines()[assignments[1].end_lineno:]) + "\n"
    contents = {relative: (ROOT / "scripts" / "separation" / relative).read_text(encoding="utf-8")
                for relative in PAYLOAD_FILES}
    hashes = {relative: hashlib.sha256(value.encode("utf-8")).hexdigest() for relative, value in contents.items()}
    cell["source"] = ("ENGINE_FILES = " + json.dumps(contents, indent=2, ensure_ascii=True)
                      + "\nENGINE_SHA256 = " + json.dumps(hashes, indent=2) + "\n" + trailing).splitlines(keepends=True)
    NOTEBOOK.write_text(json.dumps(notebook, indent=2, ensure_ascii=False) + "\n", encoding="utf-8", newline="\n")


if __name__ == "__main__":
    refresh()
