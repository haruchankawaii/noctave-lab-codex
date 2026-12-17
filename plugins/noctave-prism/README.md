# Noctave Prism 2.0

A Windows x64 VST3 instrument with 20-note polyphony, 256 factory sounds in eight categories and four editions per sound. All oscillators are synthesized locally. The plugin requires no sample library, network or graphics driver extensions.

## Play

Drag Noctave Prism from the Noctave Lab Library onto an instrument track. For another Windows x64 host, copy the entire `Noctave Prism.vst3` folder into a scanned directory and rescan it. Keep a single copy in the host's scan paths.

Click the preset title or **Presets**. Search by name or category, filter by favorites, or step through results with the arrow keys. Click a row to load it, double-click to return to the editor. The star uses the same local favorites file as Prism 1.1. The header arrows cycle the full collection.

Choose **Original**, **Dusk** for a darker sound, **Wide** for more spread or **Flux** for changing timbres. Switching sounds or editions loads the factory settings. Save edits in the host project before switching.

Try **Concrete Reese** in the low register, **Halcyon Anthem** for a melody, **Cathedral Halo** for long chords, or hold one note on **Waltz of Sparks** with the transport set to your song tempo.

## Edit

Drag a knob or waveform vertically. Hold Shift for fine adjustments. Double-click a knob face to reset the parameter. Click the number, type a value like `2.5k` or `1.2s`, and press Enter. Escape cancels input.

- **Oscillators** combines two oscillators with shared unison and a separate stereo C oscillator. A and B use the eight classic tables. C has twelve new harmonic families. The power icon sets the layer level to zero and restores its previous level. B can still modulate A. Drag the filter graph to change cutoff and resonance, or drag envelope handles.
- **Voice** controls the sub and noise, phase bend, cross FM, ring modulation, transient pitch and tone filter. Negative C contour creates a strike, positive contour a swell. Split detunes the two sides. Bypass sends part of C around both filters, keeping the amplitude envelope and effects.
- **Motion** sets the two LFOs, modulation envelope and 12 rhythmic patterns. Each held note starts its own eight-step cycle. Step pitches are relative semitones. Depth blends the rhythmic gate, zero disables the pattern. Tempo follows the host.
- **Matrix** routes up to eight sources. The four additional routes include the extra macros, note sequencer, keyboard position, C destinations and resonance. Hold a note and move the mod wheel or turn the four performance knobs.
- **Effects** controls harmonic drive, stereo-linked multiband compression, treble shelf, chorus, delay, room reverb and final stereo width and mono bass. The plots describe settings rather than metering the active audio.

## Compatibility

The VST class IDs, previous parameter IDs, numeric ranges, factory list and preset indices are unchanged. Version 2 reads NPRISM01 and NPRISM02 state with new processing neutral. Loading a factory sound afresh uses the new bank. Programs selected only by automation use the selected sound in the current bank. Re-saved legacy sessions carry their original delay startup behavior in NPRISM3L state. Version 1 cannot read the new state formats.

## Build and test

Run `./scripts/build-prism.ps1` from the repository root. The bundle goes to `dist/Plugins/Noctave Prism.vst3`. Tests cover the 1,024 sound and edition combinations, state formats, DSP and native editor interactions. Set PRISM_CAPTURE to a directory to save the six editor views during tests.

For 48 kHz stereo comparison renders, set PRISM_RENDER to a directory and run the following command. Also set PRISM_AUDIT=1 to measure all 256 originals. Files are interleaved little-endian float32 audio and a CSV of stereo RMS, peak, and mono fold-down.

```powershell
cargo test --manifest-path plugins/noctave-prism/Cargo.toml --target-dir target/prism --release --lib -- showcase::render --ignored
```
