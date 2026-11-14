"""Install MIDI model dependencies in an owned, isolated NOCTAVE runtime.

An existing separation runtime and its ready.json remain valid and unchanged.
A standalone MIDI runtime downloads only MIDI models, not separation weights.
"""
from __future__ import annotations

import argparse
from contextlib import contextmanager
import json
import os
from pathlib import Path
import re
import signal
import subprocess
import sys
import threading
import venv

ENGINE_VERSION = "1.0.0"
OWNERS = {"noctave-transcription-runtime", "noctave-separation-runtime"}
_EMIT_LOCK = threading.Lock()


class SetupError(RuntimeError):
    pass


class Cancelled(SetupError):
    pass


def emit(event):
    with _EMIT_LOCK:
        print(json.dumps(event, ensure_ascii=True, allow_nan=False), flush=True)


def progress_event(percent, message):
    emit({"type": "progress", "phase": "setup", "percent": percent, "message": message})


def check_cancel(cancel_file):
    if cancel_file is not None and Path(cancel_file).exists():
        raise Cancelled("Transcription setup cancelled; rerun to continue.")


def safe_child(directory, name):
    path = directory / name
    if path.is_symlink() or not path.resolve().is_relative_to(directory):
        raise SetupError("Unsafe runtime path.")
    return path


def atomic_json(path, doc):
    temporary = safe_child(path.parent, path.name + ".partial")
    try:
        with temporary.open("w", encoding="utf-8", newline="\n") as handle:
            json.dump(doc, handle, indent=2, ensure_ascii=True, allow_nan=False)
            handle.flush()
            os.fsync(handle.fileno())
        temporary.replace(path)
    finally:
        temporary.unlink(missing_ok=True)


@contextmanager
def runtime_lock(directory):
    # Share the separation installer's lock: two pip processes must not mutate
    # the same environment simultaneously.
    path = safe_child(directory, ".lock")
    handle = path.open("a+b")
    try:
        if handle.tell() == 0:
            handle.write(b"0")
            handle.flush()
        handle.seek(0)
        try:
            if os.name == "nt":
                import msvcrt
                msvcrt.locking(handle.fileno(), msvcrt.LK_NBLCK, 1)
            else:
                import fcntl
                fcntl.flock(handle.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
        except OSError as error:
            raise SetupError("This NOCTAVE runtime is already being installed.") from error
        yield
    finally:
        handle.close()


def terminate_process_tree(process):
    """Terminate only our installer tree, including Windows venv redirectors."""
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


def run(command, cancel_file=None, protocol=False, capture=False):
    check_cancel(cancel_file)
    flags = subprocess.CREATE_NO_WINDOW if os.name == "nt" else 0
    process = subprocess.Popen(command, stdout=subprocess.PIPE if protocol or capture else sys.stderr,
                               stderr=sys.stderr, text=protocol or capture,
                               encoding="utf-8" if protocol or capture else None,
                               creationflags=flags, start_new_session=os.name != "nt")
    reader = None
    worker_errors, captured = [], []
    if protocol or capture:
        def forward_events():
            for line in process.stdout:
                if capture:
                    if sum(map(len, captured)) < 16384:
                        captured.append(line)
                    continue
                try:
                    event = json.loads(line)
                    if event.get("type") == "progress":
                        emit(event)
                    elif event.get("type") in ("error", "cancelled"):
                        message = event.get("message", "Transcription model preparation failed")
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
                        raise Cancelled("Transcription setup cancelled; rerun to continue.")
                    raise SetupError(worker_errors[-1] if worker_errors else "Transcription runtime installation failed; see the setup log.")
                return "".join(captured) if capture else None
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


def probe_torch(python, cancel_file=None):
    code = ("import importlib.util,json; "
            "found=importlib.util.find_spec('torch'); "
            "exec('import torch' if found else ''); "
            "print(json.dumps({'version':torch.__version__,'cuda_build':bool(torch.version.cuda)} if found else None))")
    output = run([str(python), "-c", code], cancel_file, capture=True)
    try:
        result = json.loads(output)
        if result is not None and (not isinstance(result, dict) or not isinstance(result.get("version"), str)):
            raise ValueError()
        return result
    except (ValueError, TypeError) as error:
        raise SetupError("Could not inspect the isolated runtime's PyTorch version.") from error


def setup_runtime(runtime_dir, device="cpu", cancel_file=None):
    if not (3, 11) <= sys.version_info[:2] <= (3, 12):
        raise SetupError("Install Python 3.11 or 3.12 to set up the local MIDI runtime.")
    if device not in ("cpu", "cuda"):
        raise SetupError("Setup device must be cpu or cuda.")
    runtime = Path(runtime_dir).resolve()
    runtime.mkdir(parents=True, exist_ok=True)
    with runtime_lock(runtime):
        check_cancel(cancel_file)
        marker = safe_child(runtime, "runtime-owner.json")
        if marker.exists():
            if marker.stat().st_size > 4096:
                raise SetupError("Invalid runtime ownership marker.")
            ownership = json.loads(marker.read_text(encoding="utf-8"))
            if ownership.get("owner") not in OWNERS:
                raise SetupError("This runtime directory belongs to another application.")
            if ownership["owner"] == "noctave-transcription-runtime":
                # Both tools share separator-runtime. Keep the legacy shared
                # owner understood by the audio installer's existing guard.
                atomic_json(marker, {**ownership, "owner": "noctave-separation-runtime"})
        else:
            if any(path.name != ".lock" for path in runtime.iterdir()):
                raise SetupError("Runtime directory must be empty or owned by NOCTAVE.")
            atomic_json(marker, {"owner": "noctave-separation-runtime"})
        environment = safe_child(runtime, "venv")
        python = environment / ("Scripts/python.exe" if os.name == "nt" else "bin/python")
        if python.is_symlink() or not python.resolve().is_relative_to(environment.resolve()):
            raise SetupError("Unsafe runtime Python path.")
        ready = safe_child(runtime, "transcription-ready.json")
        ready.unlink(missing_ok=True)
        progress_event(0, "Preparing the isolated MIDI runtime")
        if not python.exists():
            venv.EnvBuilder(with_pip=True).create(environment)
        check_cancel(cancel_file)
        torch_info = probe_torch(python, cancel_file)
        if torch_info is None:
            progress_event(20, f"Installing PyTorch for {device.upper()}")
            suffix = "cpu" if device == "cpu" else "cu124"
            run([str(python), "-m", "pip", "install", "--disable-pip-version-check", f"torch==2.6.0+{suffix}",
                 "--index-url", f"https://download.pytorch.org/whl/{suffix}"], cancel_file)
            torch_info = probe_torch(python, cancel_file)
        version = re.match(r"^(\d+)\.(\d+)", torch_info["version"]) if torch_info else None
        if not version or tuple(map(int, version.groups())) < (2, 6):
            raise SetupError("The owned runtime needs PyTorch 2.6 or newer. Existing PyTorch is preserved; select a fresh MIDI runtime.")
        if device == "cuda" and not torch_info["cuda_build"]:
            progress_event(30, "Keeping the existing CPU PyTorch build; choose a fresh runtime to install CUDA")
        progress_event(35, "Installing piano and sustained-instrument dependencies")
        root = Path(__file__).resolve().parent
        run([str(python), "-m", "pip", "install", "--disable-pip-version-check", "-r", str(root / "requirements.txt")], cancel_file)
        assets = safe_child(runtime, "transcription-assets")
        progress_event(70, "Preparing checksum-verified MIDI model assets")
        run([str(python), str(root / "engine.py"), "--prepare-assets", "--assets-dir", str(assets),
             *(["--cancel-file", str(cancel_file)] if cancel_file else [])], cancel_file, protocol=True)
        run([str(python), "-c", "import torch,numpy,scipy,soundfile,piano_transcription_inference,torchlibrosa,librosa,onnxruntime,mido,imageio_ffmpeg"], cancel_file)
        check_cancel(cancel_file)
        # Asset constants are imported by their absolute module location only
        # after the worker has verified them, avoiding another engine.py module.
        import importlib.util
        spec = importlib.util.spec_from_file_location("_noctave_transcription_setup_assets", root / "assets.py")
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
        actual_device = "cuda" if torch_info["cuda_build"] else "cpu"
        atomic_json(ready, {"schema_version": 1, "owner": "noctave-transcription-runtime",
                            "engine_version": ENGINE_VERSION, "python": str(python), "assets_dir": str(assets),
                            "device": actual_device, "requested_device": device,
                            "torch_version": torch_info["version"],
                            "model_sha256": {name: asset["sha256"] for name, asset in module.ASSETS.items()}})
        progress_event(100, "MIDI transcription runtime is ready")
        emit({"type": "complete", "python": str(python), "assets_dir": str(assets), "device": actual_device})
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
        emit({"type": "cancelled", "message": str(error) or "MIDI setup cancelled; rerun to continue."})
        return 2
    except Exception as error:
        emit({"type": "error", "message": str(error), "error_class": type(error).__name__})
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
