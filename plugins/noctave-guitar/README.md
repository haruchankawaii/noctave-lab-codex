# Noctave Guitar

Noctave Guitar is a Windows x64 electric guitar VST3. Sustains and legato come from studio direct-input recordings of a Gibson SG Standard with bridge and neck humbuckers. It has 18 factory presets, including clean DI for external amps, shoegaze textures, and drop-tuned metal tones. Plug-in instances share one sample bank.

Open **Library → Instruments** in Noctave Lab and drag **Noctave Guitar** onto a MIDI track. **Open Plug-in Window** gives access to the preset list, playing controls, amplifier, and ambience. Click a star to save a preset, then choose **Favorites only** to find it. **Double Track** uses the two independently recorded pickups as left and right performances for sustains and legato. Choose **Direct DI** to use your own amp. Strum specifies the delay per string. Positive values play from low to high, and negative values start on the high strings.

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

Set **Legato** to **Hammer / Pull** and overlap two single notes by one to three semitones in **Sustain** articulation. An ascending step plays a recorded hammer-on and a descending step plays a recorded pull-off. Releasing the second note brings back the original note if it is still held. Chords use separate strings. On frets without a dedicated take, the sampler uses a nearby recording or eases into the picked note after its attack.

**Sustain Hold** lets a released note ring for up to 6000 ms before damping starts. **Release** controls the subsequent fade, up to 4000 ms. MIDI CC64, also available as **Sustain Pedal**, can keep a note ringing while held. Chug and dead notes retain their short envelopes.

## Build and installation

Run `./scripts/build-guitar.ps1` from the repository root. The first build needs Python 3.11 or later with NumPy and SciPy and downloads the required parts of the EG-IPT archive plus two checksum-verified Guitar-TECHS archives from Zenodo. It caches the prepared bank under `target/guitar-bank`. The built VST3 plays offline. Copy the entire `Noctave Guitar.vst3` folder, including `Contents/Resources`, to use it in another Windows x64 VST3 host.

The recordings are licensed under CC BY 4.0. The authors and audio preparation are credited in `THIRD_PARTY_NOTICES.txt`. [EG-IPT](https://doi.org/10.5281/zenodo.15205644) · [Guitar-TECHS v1](https://doi.org/10.5281/zenodo.14963133) · [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)
