# Noctave Voices

Noctave Voices is a Windows x64 VST3 for wordless vocal leads, choirs, and ambient layers. It includes 80 factory presets and 923 playable samples and ensemble mixes.

Add a MIDI track in Noctave Lab and choose **Noctave Voices** in the instrument picker. Start with **Airy Solo**, **Low Choir**, **Chapel Unison**, or **Cathedral Swell**. The preset list supports search, categories, and favorites. The numeric controls accept typed values.

## Performance

- Use **Vowel A** and **Vowel B** to select the two recorded vowel sounds. **Vowel Morph** sets the starting blend. MIDI CC1 moves held notes toward Vowel B.
- VocalSet supplies the solo voices and the Low, High, Mixed, and Breath choir layers. Those choir layers combine multiple distinct singers. On **Chapel Choir**, the A layer uses the recorded unisons from the Anton Bruckner Choir. Its other vowels use the corresponding VocalSet ensembles.
- **Solo Legato** crossfades overlapping notes and connects nearby pitches. **Deep Solo** uses the recorded CC0 ah intervals for the available transitions of one to four semitones. **Short** shapes a brief syllable and uses the recorded short ah on Deep Solo.
- **Sustain Hold** adds a hold after key release or sustain pedal lift. **Release** controls the fade after the hold. Sustained presets use crossfaded loops. **Vocal Air FX** plays recorded vocal inhales, and **Reverse** reverses the early part of the recording.

## Building

Run `scripts/build-voices.ps1` from the source root on Windows. The bank builder uses Python with NumPy, SciPy, and SoundFile, plus curl for fetching the recordings. It verifies the pinned archive index and uses the archive entry checksums to read selected audio. The download and preparation cache is in `target/voices-bank`. The complete `Noctave Voices.vst3` bundle goes to `dist/Plugins`.

## License

The Noctave Voices code is available under [MIT](LICENSE). It covers the plug-in's source, `scripts/build-voices.ps1`, `scripts/prepare-voices-bank.py`, `scripts/voice_recordings.py`, and the shared plug-in modules `stereo_bank`, `sampled_space`, `sampled_vst`, `sampled_view`, `sampled_parameter`, and `favorites`.

The audio includes CC BY 4.0 and CC0 recordings. The bundled Manrope font is OFL 1.1. See the [recording credits and dependency notices](THIRD_PARTY_NOTICES.txt).
