# Noctave Forge 1.0

Rust guitar effect for Noctave Lab and Windows x64 VST3. The two builds share the editor, factory library and stereo processor. This is an audio insert. Use the clean signal of an electric guitar or the dry output of a guitar sampler.

## Playing

- Noctave Lab native — Effects → Guitar & Drive → Noctave Forge → Open Noctave Forge. The rack menu provides one starting point per genre. The editor contains the entire collection.
- VST3 — copy the complete Noctave Forge.vst3 folder to a VST3 search location and rescan. Insert it on an audio channel with stereo routing. For a mono DI, route the signal to both sides. Do not stack both editions unless intentionally reamping twice.
- Start with Input at 0 dB and DI peaks around −12 dBFS. Clean picking should still be audible. If a quiet note cuts off, lower the Gate threshold and increase Release. Wet at 0% returns the input, Output controls the processed signal.
- Quick — drag knobs vertically, hold Shift for fine moves, double-click a knob to return to the factory setting or click its number to type. The amp's Gain follows the quick Gain control. Live, Studio and Ultra select 2×, 4× or 8× internal sampling in the nonlinear preamp and power section.
- Rig — drag the four slots to swap pedal and amount together. Pre slots counts how many of those slots precede the two amps. For reverse ambience feeding fuzz, enable Pre verb and choose Reverse in Studio.
- Amp — Blend selects between paths A and B. Morph moves the remaining balance towards B. Gain, cabinet, pan and mic settings differ per path. Tone and power controls are shared. Check Phase B in mono.
- Cab — drag the markers. Horizontal offset sets the distance from cone centre, vertical movement sets mic distance. First 15 responses are edited recordings from one modified 4×12. The next 16 use filter and reflection models. Direct removes cab processing. The 12 microphone colours are DSP approximations including a flat option.
- Studio — scroll to reach delay, reverb and creative effects. Select Free to use Time directly. Synced times use the transport tempo, falling back to Tempo when unavailable. Pitch and freeze effects use short delay buffers.
- A recalls the base tone. B, C and D start with alternate clean, tight and lead settings. Save stores the current program and scene in the user library. Choose the scene then Saved to recall a custom program. Save again to replace that slot. Switching without saving discards unsaved edits. The active sound is also stored in the project.
- The Windows library lives under %LOCALAPPDATA%/Noctave Lab/forge-user-v1.json. Close other editors before updating saved settings in the same library.

## Contents

480 original recipes in 24 genres. Each bank starts with a hand-defined rig and develops 20 playing roles. Brushes, delay spacing, mic arrangement, pedals and drive vary by style. The presets share a modular signal path. No recorded guitar loops are part of the effect. Model names are voicing descriptions, not endorsements or circuit-accurate reproductions.

## Development

Run scripts/build-forge.ps1 from the repository root. Native builds use the library with default features disabled. The VST3 build includes its own HWND editor. Build the desktop binary separately with cargo build --release --bin noctave-lab.

Run cargo test --release --manifest-path plugins/noctave-forge/Cargo.toml --lib. The audit example accepts a mono 48 kHz 16-bit WAV and an output filename. It writes successive full-length stereo float32 renders in factory order. Allow 480 × frames × 8 bytes. Use a short fixture and a fresh output path.

See [IR sources](IR-SOURCES.md) for provenance and processing. The CC0 pack is embedded as filter coefficients. The amplifier illustration is an original generated asset. Test recordings are excluded from the bundle.
