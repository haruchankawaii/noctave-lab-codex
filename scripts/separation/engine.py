"""Local, resumable Mega53 stem separation, shared by NOCTAVE and Colab.

Only the verified publisher weights/configuration are fetched. Audio never leaves
this process. Stdout is a JSON-lines protocol; model/decoder diagnostics use stderr.
The selected heads are estimates and may overlap. The residual accounts for the
unattributed mixture, rather than claiming an additional identified instrument.
"""
from __future__ import annotations

import argparse
from contextlib import contextmanager, redirect_stdout
import gc
import hashlib
import json
import math
import os
from pathlib import Path
import shutil
import subprocess
import sys
import threading
import time
import urllib.request

ENGINE_VERSION = "1.1.0"
_EMIT_LOCK = threading.Lock()
SCHEMA_VERSION = 2
SAMPLE_RATE = 44100
MAX_DURATION_SECONDS = 30 * 60
DEFAULT_LABELS = ("vocal", "piano", "flute", "strings")
RELEASE_URL = "https://github.com/ZFTurbo/Music-Source-Separation-Training/releases/tag/v1.0.21"
ASSETS = {
    "mega53.ckpt": {
        "url": "https://github.com/ZFTurbo/Music-Source-Separation-Training/releases/download/v1.0.21/mvsep_mega_model_bs_roformer_53_stems_v1.ckpt",
        "sha256": "c62820893bbf86d4e734f966bd142d9157cfc8bb8e79e9d8f9ea553f3ff3519f",
        "size": 1368919887,
    },
    "mega53.yaml": {
        "url": "https://github.com/ZFTurbo/Music-Source-Separation-Training/releases/download/v1.0.21/mvsep_mega_model_bs_roformer_53_stems.yaml",
        "sha256": "7e198062a251587088adb91215a4f44ab59e67bd62fcc805cf54d6e7dfc51103",
        "size": 4184,
    },
}
MODEL_CODE = {
    "bs_roformer.py": "e6b3643ae040e63d77730313341109ca123c14f05f5a98b27a48e497b9ae3d70",
    "attend.py": "0459d799ade55541df2994b0becf7aec12214491360c5a06e346f6d615eaed15",
}


class SeparationError(RuntimeError):
    pass


class Cancelled(SeparationError):
    pass


def emit(event):
    with _EMIT_LOCK:
        print(json.dumps(event, ensure_ascii=True, allow_nan=False), flush=True)


def progress_event(callback, phase, percent, message, **extra):
    callback({"type": "progress", "phase": phase,
              "percent": max(0.0, min(100.0, float(percent))), "message": message, **extra})


def check_cancel(cancel_file):
    if cancel_file is not None and Path(cancel_file).exists():
        raise Cancelled("Separation cancelled; completed chunks are available to resume.")


def digest(path):
    result = hashlib.sha256()
    with Path(path).open("rb") as handle:
        while block := handle.read(8 * 1024 * 1024):
            result.update(block)
    return result.hexdigest()


def safe_child(directory, name):
    """Only fixed job-owned files; refuse links to unrelated user files."""
    directory = Path(directory).resolve()
    result = directory / name
    if result.is_symlink() or not result.resolve().is_relative_to(directory):
        raise SeparationError(f"Unsafe output path: {result}")
    return result


def atomic_json(path, value):
    path = Path(path)
    temporary = safe_child(path.parent, path.name + ".tmp")
    with temporary.open("w", encoding="utf-8", newline="\n") as handle:
        json.dump(value, handle, indent=2, ensure_ascii=True, allow_nan=False)
        handle.flush()
        os.fsync(handle.fileno())
    temporary.replace(path)


@contextmanager
def job_lock(directory):
    """OS-released lock also survives a forced process shutdown without a stale lock."""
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
            raise SeparationError("This separation job is already running.") from error
        yield
    finally:
        handle.close()


def prepare_assets(assets_dir, progress=emit, cancel_file=None):
    """Download fixed HTTPS publisher assets and verify before use/publication."""
    directory = Path(assets_dir).resolve()
    directory.mkdir(parents=True, exist_ok=True)
    total_size = sum(asset["size"] for asset in ASSETS.values())
    completed = 0
    with job_lock(directory):
        for filename, asset in ASSETS.items():
            check_cancel(cancel_file)
            destination = safe_child(directory, filename)
            if destination.exists():
                progress_event(progress, "assets", 100 * completed / total_size,
                               f"Verifying {filename}")
                if destination.stat().st_size != asset["size"] or digest(destination) != asset["sha256"]:
                    raise SeparationError(f"Invalid model asset {filename}; select a fresh asset cache.")
            else:
                temporary = safe_child(directory, filename + ".part")
                downloaded = temporary.stat().st_size if temporary.exists() else 0
                if downloaded > asset["size"]:
                    raise SeparationError(f"Unexpected partial asset size: {filename}.")
                if downloaded == asset["size"]:
                    if digest(temporary) != asset["sha256"]:
                        raise SeparationError(f"Invalid partial model asset {filename}; select a fresh asset cache.")
                    temporary.replace(destination)
                    completed += asset["size"]
                    progress_event(progress, "assets", 100 * completed / total_size,
                                   f"Verified {filename}", bytes_done=completed, bytes_total=total_size)
                    continue
                last_update = 0.0
                headers = {"User-Agent": "NOCTAVE-Separation/1.0"}
                if downloaded:
                    headers["Range"] = f"bytes={downloaded}-"
                request = urllib.request.Request(asset["url"], headers=headers)
                with urllib.request.urlopen(request, timeout=60) as response:
                    if not response.geturl().startswith("https://"):
                        raise SeparationError("Publisher asset redirected to an insecure URL.")
                    resumed = downloaded and getattr(response, "status", 200) == 206
                    if resumed and response.headers.get("Content-Range") != f"bytes {downloaded}-{asset['size'] - 1}/{asset['size']}":
                        raise SeparationError(f"Unexpected range response for {filename}.")
                    if not resumed:
                        downloaded = 0
                    with temporary.open("ab" if resumed else "wb") as output:
                        while block := response.read(1024 * 1024):
                            check_cancel(cancel_file)
                            output.write(block)
                            downloaded += len(block)
                            if downloaded > asset["size"]:
                                raise SeparationError(f"Unexpected size for {filename}.")
                            now = time.monotonic()
                            if now - last_update >= 0.25:
                                progress_event(progress, "assets", 100 * (completed + downloaded) / total_size,
                                               f"Downloading {filename}", bytes_done=completed + downloaded,
                                               bytes_total=total_size)
                                last_update = now
                        output.flush()
                        os.fsync(output.fileno())
                if downloaded != asset["size"] or digest(temporary) != asset["sha256"]:
                    raise SeparationError(f"Model asset verification failed: {filename}.")
                temporary.replace(destination)
            completed += asset["size"]
            progress_event(progress, "assets", 100 * completed / total_size,
                           f"Verified {filename}", bytes_done=completed, bytes_total=total_size)
    return directory


def decode_audio(source):
    import numpy as np
    import soundfile as sf
    try:
        info = sf.info(source)
        if info.duration > MAX_DURATION_SECONDS:
            raise SeparationError("Audio separation supports files up to 30 minutes; select a shorter file.")
        samples, rate = sf.read(source, dtype="float32", always_2d=True)
    except SeparationError:
        raise
    except (RuntimeError, ValueError, sf.LibsndfileError):
        decoder = shutil.which("ffmpeg")
        if decoder is None:
            try:
                import imageio_ffmpeg
                decoder = imageio_ffmpeg.get_ffmpeg_exe()
            except (ImportError, RuntimeError) as error:
                raise SeparationError("Audio format requires FFmpeg; install the separation runtime again.") from error
        flags = subprocess.CREATE_NO_WINDOW if os.name == "nt" else 0
        decoded = subprocess.run([decoder, "-hide_banner", "-loglevel", "error", "-nostdin", "-i", str(source),
                                  "-map", "0:a:0", "-t", str(MAX_DURATION_SECONDS + 1), "-ac", "2", "-ar", str(SAMPLE_RATE),
                                  "-f", "f32le", "pipe:1"],
                                 capture_output=True, check=False, creationflags=flags)
        if decoded.returncode or not decoded.stdout or len(decoded.stdout) % 8:
            raise SeparationError("Cannot decode the selected audio file.")
        samples = np.frombuffer(decoded.stdout, dtype="<f4").reshape(-1, 2).copy()
        rate = SAMPLE_RATE
    if not len(samples) or samples.shape[1] not in (1, 2) or not np.isfinite(samples).all():
        raise SeparationError("Input must contain finite mono or stereo audio.")
    if len(samples) / rate > MAX_DURATION_SECONDS:
        raise SeparationError("Audio separation supports files up to 30 minutes; select a shorter file.")
    if samples.shape[1] == 1:
        samples = np.repeat(samples, 2, axis=1)
    if rate != SAMPLE_RATE:
        from scipy.signal import resample_poly
        common = math.gcd(int(rate), SAMPLE_RATE)
        samples = resample_poly(samples, SAMPLE_RATE // common, int(rate) // common, axis=0).astype(np.float32)
    if len(samples) > SAMPLE_RATE * MAX_DURATION_SECONDS:
        raise SeparationError("Audio separation supports files up to 30 minutes; select a shorter file.")
    return samples


def load_predictor(assets_dir, labels, device, threads=2):
    import numpy as np
    import torch
    import yaml
    if device not in ("auto", "cpu", "cuda"):
        raise SeparationError("Device must be auto, cpu, or cuda.")
    selected_device = "cuda" if device == "auto" and torch.cuda.is_available() else device
    if selected_device == "auto":
        selected_device = "cpu"
    if selected_device == "cuda" and not torch.cuda.is_available():
        raise SeparationError("CUDA is unavailable in this Python runtime; choose CPU or a GPU runtime.")
    torch.set_num_threads(threads)
    try:
        torch.set_num_interop_threads(threads)
    except RuntimeError:
        pass  # A notebook kernel may have initialized the inter-op pool already.
    torch.manual_seed(0)
    directory = Path(assets_dir)
    for filename, asset in ASSETS.items():
        path = safe_child(directory, filename)
        if not path.is_file() or path.stat().st_size != asset["size"] or digest(path) != asset["sha256"]:
            raise SeparationError(f"Missing or invalid {filename}; prepare model assets first.")
    code_dir = Path(__file__).resolve().parent
    for filename, expected in MODEL_CODE.items():
        if digest(code_dir / "models" / "bs_roformer" / filename) != expected:
            raise SeparationError(f"Model implementation checksum failed: {filename}.")
    sys.path.insert(0, str(code_dir))
    from models.bs_roformer.bs_roformer import BSRoformer
    if Path(sys.modules[BSRoformer.__module__].__file__).resolve().parent != code_dir / "models" / "bs_roformer":
        raise SeparationError("A conflicting models module is loaded; restart the Python kernel.")
    # This fixed, checksum-verified publisher YAML contains only tuple extensions.
    class ConfigLoader(yaml.SafeLoader):
        pass
    ConfigLoader.add_constructor("tag:yaml.org,2002:python/tuple", lambda loader, node: tuple(loader.construct_sequence(node)))
    config = yaml.load((directory / "mega53.yaml").read_text(encoding="utf-8"), Loader=ConfigLoader)
    indices = [config["training"]["instruments"].index(label) for label in labels]
    state = torch.load(directory / "mega53.ckpt", map_location="cpu", weights_only=True, mmap=True)
    for wrapper in ("state", "state_dict", "model_state_dict"):
        if wrapper in state:
            state = state[wrapper]
    remapping = {old: new for new, old in enumerate(indices)}
    selected = {}
    for key, value in state.items():
        if key.startswith("mask_estimators."):
            parts = key.split(".")
            old = int(parts[1])
            if old not in remapping:
                continue
            parts[1] = str(remapping[old])
            key = ".".join(parts)
        selected[key] = value
    del state
    arguments = dict(config["model"])
    arguments["num_stems"] = len(labels)
    # Keep full float32, publisher settings, and strict loading on both devices.
    with redirect_stdout(sys.stderr):
        model = BSRoformer(**arguments)
        model.load_state_dict(selected, strict=True, assign=True)
        model.float().to(selected_device).eval()
        if selected_device == "cuda":
            configure_cuda_float32_attention(model, torch)
    del selected
    gc.collect()
    metadata = {
        "name": "MVSep Mega53 v1 BS RoFormer", "release": "v1.0.21", "url": RELEASE_URL,
        "checkpoint_sha256": ASSETS["mega53.ckpt"]["sha256"],
        "config_sha256": ASSETS["mega53.yaml"]["sha256"], "code_sha256": MODEL_CODE,
        "publisher_indices": indices, "precision": "float32", "torch_version": torch.__version__,
        "device": selected_device,
        "device_name": torch.cuda.get_device_name(0) if selected_device == "cuda" else "CPU",
    }
    if selected_device == "cuda":
        metadata["cuda_attention"] = "memory_efficient_or_math_float32; TF32 disabled"

    def predict(chunk):
        with torch.inference_mode(), redirect_stdout(sys.stderr):
            tensor = torch.from_numpy(chunk.T.copy())[None].to(selected_device)
            prediction = model(tensor)[0].float().cpu().numpy().transpose(0, 2, 1)
        return np.asarray(prediction, dtype=np.float32)

    return predict, metadata


def configure_cuda_float32_attention(model, torch_api):
    """Publisher Linux/Ampere defaults to a Flash-only FP16/BF16 kernel.

    Our input/weights deliberately stay float32. Allow the float32-compatible
    memory-efficient implementation plus math fallback, matching the publisher's
    Windows policy. This changes kernel eligibility, not weights or model layers.
    PyTorch 2.6 CUDA SDP dtype gates are defined in native/transformers/cuda/sdp_utils.cpp.
    """
    torch_api.backends.cuda.matmul.allow_tf32 = False
    torch_api.backends.cudnn.allow_tf32 = False
    for module in model.modules():
        configuration = getattr(module, "cuda_config", None)
        if configuration is not None and hasattr(configuration, "_replace"):
            module.cuda_config = configuration._replace(enable_flash=False, enable_math=True, enable_mem_efficient=True)


def chunk_positions(frames, chunk_frames, overlap=0.5):
    if frames < 1 or chunk_frames < 2048 or not 0 < overlap < 1:
        raise SeparationError("Invalid audio length, chunk size, or overlap.")
    step = round(chunk_frames * (1 - overlap))
    margin = chunk_frames - step
    padded_frames = max(chunk_frames, frames + 2 * margin)
    positions = list(range(0, padded_frames - chunk_frames + 1, step))
    if positions[-1] != padded_frames - chunk_frames:
        positions.append(padded_frames - chunk_frames)
    return positions, margin, padded_frames


def validate_labels(labels):
    labels = tuple(labels)
    if not labels or len(labels) > 4 or len(set(labels)) != len(labels) or any(label not in DEFAULT_LABELS for label in labels):
        raise SeparationError("Select one to four distinct sources: vocal, piano, flute, strings.")
    return labels


def claim_job(directory, provenance):
    directory = Path(directory).resolve()
    directory.mkdir(parents=True, exist_ok=True)
    owner = safe_child(directory, "job.json")
    if owner.exists():
        saved = json.loads(owner.read_text(encoding="utf-8"))
        if saved.get("provenance") != provenance or saved.get("owner") != "noctave-separation":
            raise SeparationError("This output folder belongs to another source/settings; choose a new folder.")
    else:
        unexpected = [path for path in directory.iterdir() if path.name != ".lock"]
        if unexpected:
            raise SeparationError("Output folder must be empty or belong to this separation job.")
        atomic_json(owner, {"owner": "noctave-separation", "schema_version": SCHEMA_VERSION, "provenance": provenance})
    return directory


def atomic_wave(path, samples):
    import soundfile as sf
    path = Path(path)
    temporary = safe_child(path.parent, path.stem + ".tmp.wav")
    sf.write(temporary, samples, SAMPLE_RATE, subtype="FLOAT")
    temporary.replace(path)


@contextmanager
def spatial_buffers(directory):
    """Song-sized spatial outputs use only job-owned scratch mappings, never RAM copies."""
    import numpy as np
    mappings = []
    folder = safe_child(directory, ".spatial-work")
    def allocate(_name, shape, dtype):
        folder.mkdir(exist_ok=True)
        path = safe_child(folder, f"{len(mappings):02d}.f32")
        # The caller holds the job lock. These fixed scratch files are not checkpoints.
        array = np.memmap(path, mode="w+", dtype=dtype, shape=shape)
        mappings.append((array, path))
        return array
    try:
        yield allocate
    finally:
        for array, path in mappings:
            array._mmap.close()
            path.unlink(missing_ok=True)
        if folder.is_dir():
            try:
                folder.rmdir()
            except OSError:
                pass  # Never remove files this invocation did not create.


def process_chunks(samples, directory, labels, predictor, provenance, progress=emit, cancel_file=None):
    with spatial_buffers(directory) as allocator:
        return _process_chunks(samples, directory, labels, predictor, provenance, progress, cancel_file, allocator)


def _process_chunks(samples, directory, labels, predictor, provenance, progress, cancel_file, allocator):
    """Immutable per-chunk checkpoints avoid rewriting the full song on each step."""
    import numpy as np
    positions = provenance["positions"]
    margin = provenance["margin"]
    padded_frames = provenance["padded_frames"]
    chunk_frames = provenance["chunk_frames"]
    padding_right = padded_frames - len(samples) - margin
    padded = np.pad(samples, ((margin, padding_right), (0, 0)), mode="reflect" if len(samples) > 1 else "edge")
    chunks = safe_child(directory, ".chunks")
    chunks.mkdir(exist_ok=True)
    completed = 0
    elapsed = 0.0
    chunk_records = []
    for ordinal, position in enumerate(positions):
        check_cancel(cancel_file)
        target = safe_child(chunks, f"{ordinal:06d}.npz")
        metadata_path = safe_child(chunks, f"{ordinal:06d}.json")
        metadata = None
        if target.exists() and metadata_path.exists():
            metadata = json.loads(metadata_path.read_text(encoding="utf-8"))
            if metadata.get("position") != position or metadata.get("sha256") != digest(target):
                raise SeparationError(f"Chunk checkpoint {ordinal + 1} is damaged; choose a new output folder.")
        else:
            started = time.monotonic()
            predicted = predictor(padded[position:position + chunk_frames])
            if predicted.shape != (len(labels), chunk_frames, 2) or not np.isfinite(predicted).all():
                raise SeparationError("Model returned invalid stereo samples.")
            temporary = safe_child(chunks, target.name + ".tmp")
            with temporary.open("wb") as handle:
                np.savez(handle, samples=np.asarray(predicted, dtype=np.float32))
                handle.flush()
                os.fsync(handle.fileno())
            temporary.replace(target)
            metadata = {"position": position, "sha256": digest(target), "seconds": time.monotonic() - started}
            atomic_json(metadata_path, metadata)
        completed += 1
        elapsed += float(metadata["seconds"])
        chunk_records.append(metadata)
        atomic_json(safe_child(directory, "progress.json"), {"chunks_completed": completed, "chunks_total": len(positions)})
        progress_event(progress, "inference", 100 * completed / len(positions),
                       f"Separated {completed} of {len(positions)} chunks", chunks_done=completed, chunks_total=len(positions))
    check_cancel(cancel_file)
    progress_event(progress, "inference", 100, "Blending completed stereo chunks",
                   chunks_done=len(positions), chunks_total=len(positions))
    output = np.zeros((len(labels), padded_frames, 2), dtype=np.float32)
    weights = np.zeros(padded_frames, dtype=np.float32)
    window = np.maximum(np.hanning(chunk_frames).astype(np.float32), 1e-5)
    for ordinal, position in enumerate(positions):
        check_cancel(cancel_file)
        with np.load(safe_child(chunks, f"{ordinal:06d}.npz"), allow_pickle=False) as archive:
            predicted = archive["samples"]
            if predicted.shape != (len(labels), chunk_frames, 2) or not np.isfinite(predicted).all():
                raise SeparationError("Invalid chunk checkpoint shape/content.")
            output[:, position:position + chunk_frames] += predicted * window[None, :, None]
        weights[position:position + chunk_frames] += window
    output /= np.maximum(weights, 1e-12)[None, :, None]
    output = output[:, margin:margin + len(samples)]
    residual = samples - output.sum(axis=0)
    if not np.isfinite(output).all() or not np.isfinite(residual).all():
        raise SeparationError("Invalid final audio values.")
    spatial_report = None
    estimates = [(label, f"raw-{label}.wav", value, "estimate", {}) for label, value in zip(labels, output)]
    if provenance["stereo_positions"]:
        from spatial import split_streams
        streams, uncertain, spatial_report = split_streams(
            output, labels, SAMPLE_RATE, max_streams=provenance["max_streams"],
            check_cancel=lambda: check_cancel(cancel_file),
            progress=lambda percent, message: progress_event(progress, "spatial", percent, message), allocator=allocator)
        estimates = []
        for index, stream in enumerate(streams):
            label = stream["label"]
            metadata = {}
            filename = f"raw-{label}.wav"
            if stream.get("instance_id") is not None:
                position = stream["spatial_role"]
                filename = f"raw-{label}-{index + 1}.wav"
                ordinal = stream["instance_id"].rsplit("-", 1)[-1]
                metadata = {"instrument": label, "instance_id": stream["instance_id"],
                            "display_name": f"{label.title()} {position.title()} {ordinal}",
                            "pan": float(stream["pan"]), "confidence": float(stream["confidence"]),
                            "parent": label, "spatial_role": position}
            estimates.append((label, filename, stream["samples"], "estimate", metadata))
        residual += uncertain
        if len(estimates) > provenance["max_streams"] or not np.isfinite(residual).all():
            raise SeparationError("Invalid stereo-position output.")
    paths = [("original", "original.wav", samples, "original", {}), *estimates,
             ("residual", "raw-residual.wav", residual, "residual", {})]
    progress_event(progress, "saving", 0, "Saving stereo estimates and remaining audio")
    files = []
    for index, (label, filename, values, role, metadata) in enumerate(paths):
        check_cancel(cancel_file)
        target = safe_child(directory, filename)
        atomic_wave(target, values)
        files.append({"label": label, "file": filename, "sha256": digest(target), "role": role, **metadata})
        progress_event(progress, "saving", 100 * (index + 1) / len(paths), f"Saved {label}")
    accounting_peak_error = 0.0
    for start in range(0, len(samples), 65536):
        check_cancel(cancel_file)
        restored = np.zeros_like(samples[start:start + 65536])
        for _, _, values, _, _ in estimates:
            restored += values[start:start + 65536]
        error = restored + residual[start:start + 65536] - samples[start:start + 65536]
        accounting_peak_error = max(accounting_peak_error, float(np.max(np.abs(error))))
    report = {"inference_seconds": elapsed, "chunks": chunk_records,
                   "accounting_peak_error": accounting_peak_error,
                   "normalization": "None; original mixture gain retained",
                   "caution": "Estimates can contain overlap/leakage. Residual is unattributed audio, not an identified instrument."}
    if spatial_report is not None:
        report["spatial"] = spatial_report
    return files, report


def separate(input_path, output_dir, assets_dir, labels=DEFAULT_LABELS, device="auto", progress=emit,
             cancel_file=None, chunk_seconds=10.0, overlap=0.5, threads=2, *, predictor_factory=None,
             stereo_positions=False, max_streams=5):
    """Separate one file. Rerun with identical settings to reuse completed chunks.

    predictor_factory exists for offline contract tests, not a CLI selection.
    The production factory always uses the checksum-verified publisher model.
    """
    labels = validate_labels(labels)
    schema_version = SCHEMA_VERSION if stereo_positions else 1
    if not isinstance(stereo_positions, bool):
        raise SeparationError("Stereo-position separation must be enabled or disabled.")
    if isinstance(max_streams, bool) or not isinstance(max_streams, int) or not len(labels) <= max_streams <= 5:
        raise SeparationError("The source-estimate limit must cover selected sources and be at most five.")
    spatial_provenance = None
    if stereo_positions:
        import spatial
        spatial_provenance = {"algorithm_version": spatial.SPATIAL_VERSION,
                              "code_sha256": digest(spatial.__file__), "configuration": dict(spatial.SPATIAL_CONFIG)}
    if not math.isfinite(chunk_seconds) or not 0.1 <= chunk_seconds <= 30:
        raise SeparationError("Chunk length must be between 0.1 and 30 seconds.")
    if not isinstance(threads, int) or not 1 <= threads <= 32:
        raise SeparationError("Thread count must be between 1 and 32.")
    source = Path(input_path).resolve()
    if not source.is_file():
        raise SeparationError("Selected audio file does not exist.")
    directory = Path(output_dir).resolve()
    if source.is_relative_to(directory):
        raise SeparationError("The input audio must be outside the output job folder.")
    directory.mkdir(parents=True, exist_ok=True)
    with job_lock(directory):
        check_cancel(cancel_file)
        progress_event(progress, "decoding", 0, "Reading stereo audio")
        source_sha = digest(source)
        samples = decode_audio(source)
        check_cancel(cancel_file)
        positions, margin, padded_frames = chunk_positions(len(samples), round(chunk_seconds * SAMPLE_RATE), overlap)
        progress_event(progress, "loading", 0, "Loading verified source-separation model")
        predictor, model = (predictor_factory or load_predictor)(assets_dir, labels, device, threads)
        provenance = {"engine_version": ENGINE_VERSION, "source_sha256": source_sha,
                      "sample_rate": SAMPLE_RATE, "frames": len(samples), "channels": 2, "labels": list(labels),
                      "chunk_frames": round(chunk_seconds * SAMPLE_RATE), "overlap": overlap, "positions": positions,
                      "margin": margin, "padded_frames": padded_frames, "model": model, "threads": threads,
                      "stereo_positions": stereo_positions, "max_streams": max_streams,
                      "spatial": spatial_provenance}
        claim_job(directory, provenance)
        files, report = process_chunks(samples, directory, labels, predictor, provenance, progress, cancel_file)
        check_cancel(cancel_file)
        if digest(source) != source_sha:
            raise SeparationError("Input changed during analysis; select a fresh output folder.")
        report.update({"schema_version": schema_version, "engine_version": ENGINE_VERSION,
                       "chunk_seconds": chunk_seconds, "overlap": overlap, "model": model,
                       "stereo_positions": stereo_positions, "max_streams": max_streams,
                       "spatial_provenance": spatial_provenance})
        atomic_json(safe_child(directory, "report.json"), report)
        original = files.pop(0)
        original.update({"name": source.name, "original_sha256": source_sha})
        manifest = {"schema_version": schema_version, "engine_version": ENGINE_VERSION,
                    "sample_rate": SAMPLE_RATE, "channels": 2, "frames": len(samples),
                    "duration_seconds": len(samples) / SAMPLE_RATE, "source": original,
                    "stems": files, "model": model, "device": model["device"], "report": "report.json"}
        manifest_path = safe_child(directory, "manifest.json")
        atomic_json(manifest_path, manifest)
        progress_event(progress, "complete", 100, "Stereo stems are ready")
        return manifest_path


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--input", type=Path)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--assets-dir", type=Path, required=True)
    parser.add_argument("--labels", nargs="+", default=list(DEFAULT_LABELS))
    parser.add_argument("--device", choices=("auto", "cpu", "cuda"), default="auto")
    parser.add_argument("--cancel-file", type=Path)
    parser.add_argument("--prepare-assets", action="store_true")
    parser.add_argument("--chunk-seconds", type=float, default=10.0)
    parser.add_argument("--threads", type=int, default=2)
    parser.add_argument("--stereo-positions", action="store_true")
    parser.add_argument("--max-streams", type=int, default=5)
    args = parser.parse_args(argv)
    try:
        if args.prepare_assets:
            prepare_assets(args.assets_dir, cancel_file=args.cancel_file)
            emit({"type": "complete", "assets_dir": str(args.assets_dir.resolve())})
        else:
            if args.input is None or args.output is None:
                raise SeparationError("--input and --output are required.")
            # Library/model warnings must never contaminate the JSON protocol.
            manifest = separate(args.input, args.output, args.assets_dir, args.labels, args.device,
                                cancel_file=args.cancel_file, chunk_seconds=args.chunk_seconds, threads=args.threads,
                                stereo_positions=args.stereo_positions, max_streams=args.max_streams)
            emit({"type": "complete", "manifest": str(manifest)})
        return 0
    except (Cancelled, KeyboardInterrupt) as error:
        emit({"type": "cancelled", "message": str(error) or "Cancelled; completed chunks can be resumed."})
        return 2
    except Exception as error:
        emit({"type": "error", "message": str(error), "error_class": type(error).__name__})
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
