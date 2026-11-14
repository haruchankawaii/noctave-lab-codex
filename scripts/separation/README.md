# NOCTAVE source separation

This is the shared local/Colab audio engine. It does not transcribe MIDI. The
publisher's four requested Mega53 heads (vocal, piano, flute, strings) use the
same backbone, float32 inference, 10-second chunks and 50% overlap as the accepted
experiment. A residual stem retains everything unaccounted for. Predictions
can overlap or leak; residual is not a fifth identified instrument.

Stereo channels, sample alignment and mixture gain are retained. No independent
normalization or limiter is applied. Non-44.1 kHz input is resampled to the model's
44.1 kHz grid, and mono input is duplicated to stereo. Input files are not edited.
All processing is local; only fixed publisher model assets are downloaded.
Files up to 30 minutes are supported; longer recordings should be split first.

## Local setup

Python 3.11 or 3.12 is required. The worker creates an isolated environment in an
explicitly chosen directory, leaving system Python/settings unchanged:

```powershell
.\scripts\separation\setup.ps1 -RuntimeDir "C:\chosen\noctave-separation"
```

For a compatible NVIDIA GPU, choose `-Device cuda`; this installs PyTorch 2.6.0
from the official cu124 wheel index. CPU is the default local installation.
Setup downloads a 1,368,919,887-byte checkpoint on first use and verifies the
publisher's SHA-256 before loading. A typical four-head process needs several
GB of RAM. GPU availability and speed must be measured on the actual device.
`ready.json` is published atomically only after dependencies import successfully
and all model assets pass verification. An existing Python executable alone does
not indicate a completed installation.

```powershell
& "C:\chosen\noctave-separation\venv\Scripts\python.exe" `
  .\scripts\separation\engine.py --input "C:\music\song.mp3" `
  --output "C:\music\separated-song" --assets-dir "C:\chosen\noctave-separation\assets" `
  --labels vocal piano flute strings --device auto
```

Add `--stereo-positions --max-streams 5` to enable optional stereo grouping.
This can separate two stable, concurrently active pan groups within a selected
instrument category. The global limit is **five source estimates**, excluding
Residual. Four selected categories can therefore gain one extra estimate; the
strongest supported split takes the available slot. Weak, mono, sequentially
panning or unresolved categories retain their original estimate. The engine
does not create extra outputs to reach five.

Stereo grouping follows sparse time-frequency pan clustering inspired by
[DUET](https://www.ee.columbia.edu/~dpwe/papers/YilR02-bsstfm.pdf) and
[ADRess](https://arrow.tudublin.ie/argcon/35/). It applies shared masks to both
complex stereo channels; it does not solo channels or pan audio again. Mixed or
uncertain bins from split categories go to Residual. A position group may contain
several performers, and colocated/unison/reverberant sources may remain mixed.
Confidence is heuristic evidence for a position, not a calibrated identity
probability. Source estimates plus Residual still reconstruct the original mix.

## Integration contract

Stdout contains one JSON object per line. Progress events contain `type`, `phase`,
`percent` and `message`. Percent refers to the named phase: inference uses actual
completed chunk count, `spatial` reports measured analysis/resynthesis work,
model downloading uses verified expected byte count,
and saving uses output file count. Dependency installation reports completed
stages, rather than estimating download completion from a timer. `complete`
contains the absolute `manifest` path. `error` exits 1; `cancelled` exits 2.
Library/model diagnostics use stderr. Supply `--cancel-file PATH` and create that
file to stop cooperatively between inference chunks or spatial analysis batches.
Remove it before resuming.

Run again with the same input, labels, chunk size, engine/model/device and output
folder to reuse verified completed chunks. Stereo grouping flags, stream budget,
algorithm configuration and helper-source hash are also immutable job provenance.
Different settings or input hashes
require a new output folder. OS file locks prevent two workers from writing the
same job. Forced termination can lose only the current uncommitted chunk.

`manifest.json` remains schema version 1 in normal mode and uses schema version 2
with stereo grouping enabled. `source.file` and every `stems[].file` are
relative paths alongside the manifest; every WAV includes its SHA-256. `source`
records both the decoded WAV hash and the untouched source-file hash. WAVs are
32-bit float stereo, 44,100 Hz, with exactly `frames` samples. `original.wav` plus
the requested estimates and residual are portable. Schema 2 permits repeated
category labels only for explicit instances with unique `instance_id`,
`instrument` and `parent` equal to the category, `display_name`, finite `pan`
(-1 left to +1 right), `confidence` (0 to 1), and `spatial_role`
(`left`, `center`, `right`). Residual has no instance metadata. There are at most
five estimates and exactly one Residual. Numeric pan describes audio already in
the stereo WAV; imported tracks keep pan at center to avoid applying it twice.
A Colab ZIP should contain `manifest.json`, `report.json`, `original.wav`, and
`raw-*.wav`, without `.chunks` or `.spatial-work`.
Importers should reject traversal, links, unexpected channels/rates/frame counts,
hash mismatches and unsupported schema versions before changing a DAW project.

Python API:

```python
from engine import separate, prepare_assets, Cancelled
prepare_assets(assets_dir, progress=callback)
manifest = separate(input_path, output_dir, assets_dir,
                    labels=("vocal", "piano", "flute", "strings"), device="cuda",
                    progress=callback, cancel_file=None, chunk_seconds=10.0, threads=2,
                    stereo_positions=False, max_streams=5)
```

Spatial output buffers use job-owned float32 memory-mapped scratch files for
long recordings. They are closed and removed after completion or cooperative
cancellation; they are recomputed from neural checkpoints on resume. The report
records candidate evidence, parent/output/uncertain energy and stream allocation.

An existing Colab CUDA PyTorch build >= 2.6 can be retained. Smaller chunks can
reduce memory but change inference context and therefore estimates; use a new
job folder and compare quality. CPU was tested with PyTorch 2.6.0+cpu. The engine
does not silently fall back from a requested CUDA device or change precision.
CUDA enables float32-compatible memory-efficient attention with math fallback
and disables TF32. The publisher's Linux Ampere Flash-only default is intended
for lower-precision tensors and would otherwise reject float32. CUDA hardware
performance has not been measured by the local CPU contract tests.

## Provenance and licensing

Weights/config: [publisher release v1.0.21](https://github.com/ZFTurbo/Music-Source-Separation-Training/releases/tag/v1.0.21).
The shipped model implementation is unchanged from that tagged source, with
SHA-256 checked before loading, and carries its MIT license under `models/LICENSE`.
Model loading uses PyTorch `weights_only=True`, `mmap=True` and strict state-dict
assignment; no downloaded Python code is executed. The model license/usage terms
remain the publisher's; this integration does not relicense model checkpoints.

Tests use a fake stereo predictor to check cancellation/resume, chunk blending,
residual accounting, stale provenance, output ownership, atomic publication and
JSON protocol without repeating a lengthy neural inference job. Spatial tests
exercise actual synthetic mixtures, same-category bundle metadata, the global
budget, memmap cancellation cleanup, and portable Colab preview/export:

```powershell
& "C:\chosen\noctave-separation\venv\Scripts\python.exe" -m unittest discover -s scripts/separation -p "test_*.py"
```

After changing shared sources, refresh the notebook payload with
`python scripts/separation/sync_notebook.py`. The notebook tests require exact
source and checksum agreement, compile every code cell, and execute its embedded
bootstrap outside the repository without downloading code.
