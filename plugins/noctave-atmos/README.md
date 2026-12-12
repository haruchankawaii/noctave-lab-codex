# Noctave Atmos 1.0

Copy the whole Noctave Atmos.vst3 directory into your VST3 directory and rescan instruments.
The standalone bank needs no network or companion plugins at runtime.

Choose a scene, hold a note and drag Blend. Upper left is A, upper right B,
lower left C and lower right D. Corners isolate a layer. Level and Pitch
are independent for each source. Set a source to Off to mute it.
New notes pick up changes to sources, coarse pitch, grain size and grain mode.
X, Y and level changes also affect sounding notes.

B can play naturally or use overlapping grains. Drift scans slowly, Reverse
reads each grain backwards and Freeze holds a region. B Bloom delays its rise.
Motion and Cycle control relative layer levels. CC1 adds space, CC64 sustains.
The bend range defaults to two semitones. Field recordings ignore pitch and bend.
Sources ending in m include minor harmony. Try single roots or octaves with these.
Some plucked samples decay naturally before release ends.

## Rebuild

Use Python 3.11+, NumPy, SciPy, soundfile, curl.exe and stable Rust for Windows.
Build the Ambient Keys, Strings and Winds banks first or copy the matching PCM
files to target/atmos-source. See scripts/atmos-sources.json for SHA-256 values.
Run scripts/build-atmos.ps1. The bank builder fetches selected ranges and checks
each file hash and archive entry CRC. To export the test sequence, set ATMOS_RENDER
to an absolute output path for raw mono float32 at 24 kHz, three seconds per scene.
Run python scripts/check-atmos-scenes.py <render-file> to compare the rendered scenes.
