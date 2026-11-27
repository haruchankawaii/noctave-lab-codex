# Noctave Strings

Noctave Strings is a Windows x64 VST3 with 80 factory presets and 1,155 CC0 recordings. It covers solo violin, solo cello, contrabass, and violin, viola, and cello sections. The full and chamber ensembles blend sections across the keyboard.

Add a MIDI track in Noctave Lab and choose **Noctave Strings** in the instrument picker. The preset browser supports search, categories, and favorites. Numeric values can be typed directly into the controls.

## Performance

- **Bow Dynamics** sets the starting pressure. MIDI CC1 moves held bow notes toward the louder recorded layer without retriggering them. Short notes select their recorded dynamics and alternate takes at note-on using MIDI velocity.
- Play overlapping notes in **Solo Legato** for crossfaded transitions and a short glide on nearby intervals. A held previous note resumes when the newer note is released.
- **Sustain Hold** sets the hold after key release. **Release** sets the fade after the hold or MIDI pedal lift. The bowed recordings crossfade through sustain loops.
- **Short Bow** uses recorded spiccato for the ensemble instruments and recorded staccato for solo cello. **Marcato** adds that recording's short accent to sustain. Tremolo uses recorded tremolo where available, with modulation of the sustained bow for solo cello.
- **Vibrato Arco** uses the recorded vibrato set on contrabass and adds expressive vibrato on the other sections. **Swell** gradually increases bow pressure. **Reverse** plays the sampled attack backwards.
- **Cello Harmonics** and **Cello Body Taps** play the original effect recordings at their native pitch.

Keyswitches select the articulation for subsequent notes. MIDI 12 is C0 in the octave convention where MIDI 60 is C4.

- C0 / MIDI 12 — Sustain
- C♯0 / MIDI 13 — Short Bow
- D0 / MIDI 14 — Pizzicato
- D♯0 / MIDI 15 — Tremolo
- E0 / MIDI 16 — Marcato
- F0 / MIDI 17 — Swell
- F♯0 / MIDI 18 — Vibrato Arco

## Building

Run `scripts/build-strings.ps1` from the source root on Windows. The bank builder needs Python with NumPy, SciPy, and SoundFile, and uses curl for the pinned public downloads. Rust builds against the included Cargo.lock. The first build prepares the bank from checksummed recordings under `target/strings-bank`. The complete `Noctave Strings.vst3` bundle goes to `dist/Plugins`.

## License

The Noctave Strings source is available under [MIT](LICENSE). This covers its code in `plugins/noctave-strings`, `scripts/build-strings.ps1`, `scripts/prepare-strings-bank.py`, and the plug-in's shared Rust modules `stereo_bank`, `sampled_space`, `sampled_vst`, `sampled_view`, `sampled_parameter`, and `favorites`.

The recordings are CC0 1.0 Universal. The bundled Manrope font is OFL 1.1. See [the sample and dependency credits](THIRD_PARTY_NOTICES.txt).
