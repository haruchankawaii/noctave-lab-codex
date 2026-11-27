# Noctave Ambient Keys

Noctave Ambient Keys is a Windows x64 VST3 with 72 factory presets and 36 sample sources. The bank contains 855 selected recordings, including velocity layers and alternate takes wherever the source library provides them. Plug-in instances share one read-only copy of the bank while loaded.

In Noctave Lab, add a MIDI track and choose **Noctave Ambient Keys** in its instrument picker. **Celestial** opens by default and combines a Mustel celesta with an octave-up bowed vibraphone that rises after the initial strike. Use the preset search, category menu, and stars to build a favorites list. The instrument uses the same editable numeric fields as other Noctave plug-ins. Type a value and press Enter.

- **Layer A / B** select recordings. Layer B has independent mix, pitch, and bloom time. Use Off to remove a layer.
- **Natural** keeps the original triangle, agogo, and other untuned percussion strikes. The D minor handpan responds to the recorded notes in this mode. **Chromatic** extends the handpan and transposes percussion across the keyboard. **Reverse** plays the attack and early decay backwards.
- **Sustain Hold** sets how long a released note stays open. **Release** sets its fade once that hold ends. MIDI CC64 keeps the voice open while the pedal is down. Bowed vibraphone, bowed psaltery, and singing glass use crossfaded sustain loops. Struck and plucked sounds decay naturally.
- **Reverb** and **Echo** have independent mix and time controls. The mod wheel increases reverb and pitch bend defaults to two semitones. Host automation exposes Bend Range.

## Building

Run `scripts/build-ambient-keys.ps1` from the repository. The first build downloads the selected files into `target/ambient-keys-bank` and verifies their checksums. The bank builder uses Python with NumPy, SciPy, and SoundFile, plus `curl` and Windows `tar`. The complete VST3 directory is written to `dist/Plugins`.

Other Windows x64 hosts can scan the complete `Noctave Ambient Keys.vst3` directory. Keep `Contents/Resources` with the bundle.

The sample bank uses recordings under CC0 1.0 and CC BY 3.0. See [THIRD_PARTY_NOTICES.txt](THIRD_PARTY_NOTICES.txt) for recording credits and redistribution terms.
