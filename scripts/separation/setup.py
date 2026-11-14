"""Install an isolated separator runtime; never changes system Python/settings."""
from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import subprocess
import signal
import sys
import threading
import venv

from engine import ASSETS, ENGINE_VERSION, Cancelled, SeparationError, atomic_json, check_cancel, emit, job_lock, progress_event, safe_child


def terminate_process_tree(process):
    """Kill only the child tree we launched; Windows venv uses a redirector PID."""
    if process.poll() is not None:
        return
    if os.name == "nt":
        taskkill = str(Path(os.environ["SystemRoot"]) / "System32" / "taskkill.exe")
        subprocess.run([taskkill, "/PID", str(process.pid), "/T", "/F"],
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                       creationflags=subprocess.CREATE_NO_WINDOW, check=False)
    else:
        try:
            os.killpg(process.pid, signal.SIGTERM)
        except ProcessLookupError:
            pass
    try:
        process.wait(timeout=10)
    except subprocess.TimeoutExpired:
        if os.name == "nt":
            process.kill()
        else:
            try:
                os.killpg(process.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
        process.wait(timeout=10)


def run(command, cancel_file=None, protocol=False):
    flags = subprocess.CREATE_NO_WINDOW if os.name == "nt" else 0
    process = subprocess.Popen(command, stdout=subprocess.PIPE if protocol else sys.stderr,
                               stderr=sys.stderr, text=protocol, encoding="utf-8" if protocol else None,
                               creationflags=flags, start_new_session=os.name != "nt")
    reader = None
    worker_errors = []
    if protocol:
        def forward_events():
            for line in process.stdout:
                try:
                    event = json.loads(line)
                    if event.get("type") == "progress":
                        emit(event)
                    elif event.get("type") in ("error", "cancelled"):
                        message = event.get("message", "Asset preparation failed")
                        worker_errors.append(message)
                        print(message, file=sys.stderr, flush=True)
                except (ValueError, AttributeError):
                    print(line.rstrip(), file=sys.stderr, flush=True)
        reader = threading.Thread(target=forward_events, daemon=True)
        reader.start()
    try:
        while True:
            try:
                result = process.wait(timeout=0.25)
                if reader:
                    reader.join()
                if result:
                    if result == 2:
                        raise Cancelled("Runtime setup cancelled; rerun to continue.")
                    raise SeparationError(worker_errors[-1] if worker_errors else "Runtime installation failed; see the setup log.")
                return
            except subprocess.TimeoutExpired:
                check_cancel(cancel_file)
    except BaseException:
        terminate_process_tree(process)
        raise
    finally:
        if reader:
            reader.join(timeout=5)
        if process.stdout is not None:
            process.stdout.close()


def setup_runtime(runtime_dir, device="cpu", cancel_file=None):
    if not (3, 11) <= sys.version_info[:2] <= (3, 12):
        raise SeparationError("Install Python 3.11 or 3.12 to set up the local separator runtime.")
    if device not in ("cpu", "cuda"):
        raise SeparationError("Setup device must be cpu or cuda.")
    runtime = Path(runtime_dir).resolve()
    runtime.mkdir(parents=True, exist_ok=True)
    with job_lock(runtime):
        check_cancel(cancel_file)
        environment = safe_child(runtime, "venv")
        marker = safe_child(runtime, "runtime-owner.json")
        if not marker.exists():
            unexpected = [path for path in runtime.iterdir() if path.name != ".lock"]
            if unexpected:
                raise SeparationError("Runtime directory must be empty or owned by NOCTAVE separation.")
            marker.write_text(json.dumps({"owner": "noctave-separation-runtime"}), encoding="utf-8")
        elif json.loads(marker.read_text(encoding="utf-8")).get("owner") != "noctave-separation-runtime":
            raise SeparationError("This runtime directory belongs to another application.")
        progress_event(emit, "setup", 0, "Creating an isolated Python environment")
        python = environment / ("Scripts/python.exe" if os.name == "nt" else "bin/python")
        if not python.exists():
            venv.EnvBuilder(with_pip=True).create(environment)
        check_cancel(cancel_file)
        ready = safe_child(runtime, "ready.json")
        if ready.exists():
            ready.unlink()  # Package mutation means the previous completion claim is no longer valid.
        index = "https://download.pytorch.org/whl/cpu" if device == "cpu" else "https://download.pytorch.org/whl/cu124"
        progress_event(emit, "setup", 25, f"Installing PyTorch for {device.upper()}")
        version = "2.6.0+cpu" if device == "cpu" else "2.6.0+cu124"
        run([str(python), "-m", "pip", "install", "--disable-pip-version-check", f"torch=={version}",
             "--index-url", index], cancel_file)
        progress_event(emit, "setup", 50, "Installing audio and model dependencies")
        run([str(python), "-m", "pip", "install", "--disable-pip-version-check", "-r",
             str(Path(__file__).resolve().parent / "requirements.txt")], cancel_file)
        progress_event(emit, "setup", 75, "Downloading and checking publisher model assets")
        run([str(python), str(Path(__file__).resolve().parent / "engine.py"), "--prepare-assets",
             "--assets-dir", str(runtime / "assets"), *(["--cancel-file", str(cancel_file)] if cancel_file else [])],
            cancel_file, protocol=True)
        run([str(python), "-c", "import torch,numpy,scipy,soundfile,yaml,einops,beartype,rotary_embedding_torch,imageio_ffmpeg; assert torch.__version__.split('+')[0] == '2.6.0'"], cancel_file)
        check_cancel(cancel_file)
        atomic_json(ready, {"schema_version": 1, "owner": "noctave-separation-runtime", "engine_version": ENGINE_VERSION,
                            "python": str(python), "assets_dir": str(runtime / "assets"), "device": device,
                            "checkpoint_sha256": ASSETS["mega53.ckpt"]["sha256"],
                            "config_sha256": ASSETS["mega53.yaml"]["sha256"]})
        progress_event(emit, "setup", 100, "Separation runtime is ready")
        emit({"type": "complete", "python": str(python), "assets_dir": str(runtime / "assets"), "device": device})
        return python


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runtime-dir", type=Path, required=True)
    parser.add_argument("--device", choices=("cpu", "cuda"), default="cpu")
    parser.add_argument("--cancel-file", type=Path)
    args = parser.parse_args()
    try:
        setup_runtime(args.runtime_dir, args.device, args.cancel_file)
        return 0
    except (Cancelled, KeyboardInterrupt) as error:
        emit({"type": "cancelled", "message": str(error) or "Setup cancelled; rerun to continue."})
        return 2
    except Exception as error:
        emit({"type": "error", "message": str(error), "error_class": type(error).__name__})
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
