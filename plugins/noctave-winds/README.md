# Noctave Winds

Noctave Winds is a Windows x64 VST3 with 107 factory presets built from 1,582 recorded takes. Its 26 instrument profiles include orchestral woodwinds, four recorders, two ocarinas, alto and tenor sax, saxello, chromatic harmonica, French horn, muted and open trumpets, two trombones, and two tubas.

Add a MIDI track in Noctave Lab and choose **Noctave Winds** in the instrument picker. Try **Concert Flute**, **Tenor Sax Ballad**, **Harmon Blue Hour**, **Low Brass Weight**, or **War Tuba Staccatissimo**. The preset browser supports search, categories, and saved favorites. Numeric controls accept typed values.

## Playing

- **Instrument A** and **Instrument B** select the recordings. **Layer B Mix** blends them and **Layer B Pitch** shifts the second layer by up to an octave. **Key Range**, available in the host parameters, toggles between the extended keyboard range and notes within three semitones of a recorded anchor. Try piccolo and soprano recorder above middle C to hear their recorded register.
- **Breath** sets the initial intensity. MIDI CC1 raises it during held notes, crossfading recorded dynamics where the source has multiple layers. Velocity shapes each note's attack level and chooses layers for the recorded shorts. CC11 controls expression, CC64 controls the pedal, and pitch bend defaults to ±2 semitones.
- **Sustain Hold** adds time after releasing a key or lifting the pedal. **Release** controls the fade after the hold. Long samples use crossfaded sustain loops.
- **Solo Legato** crossfades overlapping notes with a brief glide between nearby pitches. **Marcato** shapes the attack and adds a recorded accent where available. **Swell** gradually increases breath and level. **Reverse** plays the selected recordings backward.
- Send MIDI notes **12–18** to switch, in order, to Sustain, Staccato, Staccatissimo, Vibrato, Marcato, Swell, or Fall. Vintage Trombone has recorded falls and War Tuba has recorded staccatissimo. Where an instrument lacks a separate recording for the articulation, the engine shapes its existing recording with an envelope, vibrato, or a pitch glide.

## Building

Run `scripts/build-winds.ps1` from the source root on Windows. The bank builder needs Python 3.11 or later with NumPy, SciPy, and SoundFile, plus curl to fetch recordings. It verifies pinned archives and recording checksums. The bank cache is in `target/winds-bank`. The complete `Noctave Winds.vst3` bundle goes to `dist/Plugins`.

## License

The Noctave Winds code is available under [MIT](LICENSE). It covers this plug-in, its two build scripts, and the shared modules `stereo_bank`, `sampled_space`, `sampled_vst`, `sampled_view`, `sampled_parameter`, and `favorites`.

The samples are [CC0 1.0](CC0-1.0.txt) and can be redistributed and used commercially. The bundled Manrope font is OFL 1.1. See the [recording credits and dependency notices](THIRD_PARTY_NOTICES.txt).
