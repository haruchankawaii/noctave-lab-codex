# Noctave Guitar

Noctave Guitar is a Windows x64 electric guitar VST3 built from 584 direct-input recordings of two six-string electric guitars. It has 18 factory presets, including raw DI for external amps, shoegaze textures, and drop-tuned metal tones. The bank is loaded once and shared by the plug-in's instances.

Open **Library → Instruments** in Noctave Lab and drag **Noctave Guitar** onto a MIDI track. **Open Plug-in Window** gives access to the preset list, playing controls, amplifier, and ambience. **Double Track** uses the two recorded guitars as independent left and right performances. Choose **Direct DI** to run them through your own amp. Strum specifies the delay per string. Positive values play from low to high, and negative values start on the high strings.

## Articulations

The **Articulation** menu chooses the current playing style. These MIDI note numbers also work as latching keyswitches for changes within a riff.

| MIDI note | Articulation |
| --- | --- |
| 12 | Sustain |
| 13 | Palm Mute |
| 14 | Chug |
| 15 | Dead Note |
| 16 | Harmonic 3 |
| 17 | Harmonic 5 |
| 18 | Harmonic 7 |
| 19 | Harmonic 12 |

Chug and Dead Note shorten the recorded palm mutes. To play natural harmonics on a specific string, send the MIDI note of that open string in the selected tuning. Fretted input transposes that string's recorded harmonic for artificial harmonics. Frets 5, 7 and 12 use recordings of those nodes. Fret 3 uses the octave of the fret-7 recording on the same string to produce the sixth harmonic. Pitch bend covers ±2 semitones. The modulation wheel adds vibrato.

## Build and installation

Run `./scripts/build-guitar.ps1` from the repository root. The first build needs Python 3.11 or later with NumPy and SciPy. It downloads four checksum-pinned archives from Zenodo and caches the prepared bank under `target/guitar-bank`. The built VST3 plays offline. Copy the entire `Noctave Guitar.vst3` folder, including `Contents/Resources`, to use it in another Windows x64 VST3 host.

The audio is derived from [Guitar-TECHS v1](https://doi.org/10.5281/zenodo.14963133) under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). The authors and audio preparation are credited in `THIRD_PARTY_NOTICES.txt`.
