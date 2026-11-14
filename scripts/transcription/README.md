# Local instrument transcription

This engine powers **File → Convert audio to MIDI…**. It is independent of the
monophonic Raw Idea analyzer. Piano uses the checksum-verified Kong 88-key model;
strings and wind use the pinned Spotify Basic Pitch ONNX model plus independent
pitch envelopes and articulation checks. Vocal melody additionally verifies the
sung fundamental with pYIN. Left/right inference avoids stereo phase cancellation.

```powershell
.\scripts\transcription\setup.ps1 -RuntimeDir ".\separator-runtime"
.\separator-runtime\venv\Scripts\python.exe .\scripts\transcription\engine.py `
  --input "source.wav" --output "new-result-folder" `
  --assets-dir ".\separator-runtime\transcription-assets" --role piano --device auto
```

Roles: `piano`, `strings`, `flute`, `vocal`. Devices: `auto`, `cpu`, `cuda`. Piano
uses the selected available PyTorch device. Basic Pitch uses ONNX CPU; no GPU
speed claim is made for that backend. Setup preserves an installed Torch build
in the owned shared runtime and does not download separation weights.

The worker emits JSON-lines phase progress, a final manifest path, or an error.
`--cancel-file PATH` cancels cooperatively between model windows; native DAW also
terminates its owned process tree immediately. Window checkpoints are atomic and
hash-validated. Reusing a job folder requires the same input, models, runtime,
role, and source code. New input/settings require a fresh folder. Raw candidates
retain channel evidence; matching onsets are fused and real same-pitch reattacks
receive separate note-offs. Different pitches can overlap without a voice cap.

Decoder updates in 0.25 preserve weak-frame piano keys with a sufficiently strong
pitch-specific attack and at least 50 ms of continuous key support. Short spikes
and vague weak attacks stay rejected. Regular wind reattacks can pass the vibrato
guard only with a sharp pitch-specific interruption, rapid recovery and strong
learned onset; smooth modulation and other pitches' attacks are negative controls.
Decoder versions are recorded separately from unchanged neural-window inference
identity, so verified raw window caches remain reusable. The source-code hash
still binds each published job to the decoder that produced it.

Piano adapter 1.0.2 also allows at most 40 ms for frame activity to acquire an
already detected onset, requiring at least 50 ms of same-pitch frame support
before the next attack. The publisher sees a temporary acquisition view; raw
probabilities, verified windows, onset timing and acceptance thresholds stay
unchanged. Other pitches, isolated spikes and later activity cannot supply that
support. Sustained adapter 1.2.3 preserves confirmed reattacks when independently
expanded release regions overlap, ending the earlier key before the renewed
attack. Regression coverage follows two breaths through stereo evidence merging
and MIDI note-off/note-on serialization; vibrato remains one held key. These
decoder checks do not establish the accuracy of any particular source recording.

For flute/wind, a brightness change without a pitch-specific energy interruption
also needs a strong learned onset (at least 0.70). This prevents a single breath's
changing tone color from becoming an extra MIDI attack. A deep pitch-specific
interruption can still confirm a more modest onset, and the vocal phoneme policy
is preserved before its separate pYIN check. The manifest records these thresholds;
they apply to the selected source profile without song, timestamp or pitch rules.

Results: `manifest.json` (schema1), `transcript.mid`, provenance and completed
model windows. Source hash binds the transcript to the exact input bytes.
MIDI includes estimated key release and pedal CC64. DAW note clips instead use
estimated audible sustain and retain pedal evidence in the job manifest.

Models and package provenance:

- [Kong inference](https://github.com/qiuqiangkong/piano_transcription_inference),
  [research training implementation](https://github.com/bytedance/piano_transcription),
  [publisher checkpoint](https://zenodo.org/records/4034264). 171,966,578 bytes,
  SHA256 `c3fa9730725bf4a762f1c14bc80cd5986eacda01b026f5a4a2525cd607876141`.
- [Spotify Basic Pitch](https://github.com/spotify/basic-pitch/tree/v0.4.0),
  Apache-2.0, ONNX230,444 bytes, SHA256
  `2c3c1d144bfa61ad236e92e169c13535c880469a12a047d4e73451f2c059a0ec`.

Only fixed publisher models are downloaded. Input audio is not uploaded. Models
remain estimates: leakage, octave ambiguity, weak attacks and pedal timing need
review. A monophonic vocal melody profile does not resolve an overlapping choir.
Local hardware validation is CPU only; CUDA availability must be tested on the
target device.
