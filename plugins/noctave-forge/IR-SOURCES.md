# Jester Dyne Productions - Jester's Brutal Pack 1.0

CC0, 2022, per the included handbook. [Source archive](https://darwinscat.com/sound-utils/cabinet-ir-utility/samples/jesters-brutal-pack.zip). Modified Behringer BG412S, three speaker types. First 768 frames at 48 kHz, tapered and normalized per capture. Order in cabs.bin

- 1_Cookie_Monster.wav
- 2_Darth_Genocider.wav
- 3_Kitten_Slayer.wav
- 4_Kaiju_Tamer.wav
- 5_Iceburn_Suicide.wav
- 6_Vertical_Lip_Stabber.wav
- 7_Manslaughter_Joe.wav
- 8_Big_Bubba.wav
- 9_Devils_Cunnilingus.wav
- 10_October_32th.wav
- 11_Wumbo.wav
- 12_World_Collider.wav
- 13_Cannibal_Choir.wav
- 14_Cathode_Ray_Fleshburn.wav
- 15_Impaler_Jim.wav

## Greenback responses in Forge 1.1

Jester Dyne Productions, Jester's Emerald Pack 1.0. The handbook bundled with the [original Emerald archive](https://darwinscat.com/sound-utils/cabinet-ir-utility/samples/jesters-emerald-pack.zip) dedicates the captures to CC0. See the [cabinet collection](https://darwinscat.com/sound-utils/cabinet-ir-utility). Recorded Marshall 1960AX cabinet with Celestion Greenback G-12M25W speakers. The 48 kHz responses are cropped to 2,048 frames, tapered over the last 256 and energy-normalized. The names below map directly to the additional sources in either cabinet.

| Source | Original file from the 48 kHz folder |
|---|---|
| Green 57 I | 1_Nacho_Guacamole_48.wav |
| Green 57 II | 2_Pickle_Punisher_48.wav |
| Green 57 III | 3_Wasabi_Warrior_48.wav |
| Green 606 I | 4_Pesto_Paladin_48.wav |
| Green 57 IV | 5_Don_Spinacio_48.wav |
| Green 606 II | 6_Kill_Dill_48.wav |

A microphone name on a recorded source identifies its baked-in capture. Forge models extra changes of placement, microphone colour and distance digitally.

## Guitar DI recordings

The first three auditions come from [Julian-br / GuitarJam](https://huggingface.co/datasets/Julian-br/GuitarJam/blob/main/README.md), [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/). A Fender Stratocaster was recorded direct through a Focusrite Scarlett Solo. The following excerpts are under `guitar_jam/test` in the original dataset.

| Source | Start | Length |
|---|---|---|
| [026.wav](https://huggingface.co/datasets/Julian-br/GuitarJam/resolve/main/guitar_jam/test/026.wav) | 6.70 s | 4.65 s |
| [050.wav](https://huggingface.co/datasets/Julian-br/GuitarJam/resolve/main/guitar_jam/test/050.wav) | 0.40 s | 4.20 s |
| [059.wav](https://huggingface.co/datasets/Julian-br/GuitarJam/resolve/main/guitar_jam/test/059.wav) | 18.20 s | 4.25 s |

The excerpts were converted from 44.1 to 48 kHz, trimmed, faded, peak-normalized to 0.25 and packed as signed 16-bit mono PCM.

The other three DI phrases use licensed recordings from the Noctave Guitar v2 sample bank. The original sample credits follow. These phrases are new arrangements of individual recorded notes. The three packed phrases are distributed under [Creative Commons Attribution 4.0 International](https://creativecommons.org/licenses/by/4.0/). Retain the credits and identify modifications when redistributing those recordings.

* Marco Fiorini, Nicolas Brochec, Joakim Borg and Riccardo Pasini. [EG-IPT Dataset, version 1](https://doi.org/10.5281/zenodo.15205644), 2025. [Paper](https://doi.org/10.5281/zenodo.15699591). CC BY 4.0. Picked notes from the Gibson SG Standard DI recordings form the chords and open fifths. Noctave Guitar trimmed, filtered, level-matched, tuned and resampled these recordings.
* Hegel Emmanuel Pedroza Villalobos, Termeh Taheri, Wallace Abreu, Ryan Corey and Iran R. Roman. [Guitar-TECHS v1](https://doi.org/10.5281/zenodo.14963133), 2025. [Project](https://guitar-techs.github.io/) and [paper](https://doi.org/10.1109/ICASSP49660.2025.10887996). CC BY 4.0. Noctave Guitar extracted the individual palm mutes and natural harmonics from the two DI players, trimmed, filtered, level-matched and tuned them.
* Forge uses alternate attacks, short release fades, small timing and tuning offsets, and peak normalization. Palm mute uses an E pedal at 126 BPM. Chords uses four open voicings at 108 BPM. Harmonics alternates recorded harmonic positions at 104 BPM. Rebuild these three files using `scripts/forge-guitar-auditions.py` with the licensed Noctave Guitar bank. The demo reel adds the selected rig and static playback trim.

None of the creators or equipment manufacturers endorses this product. Playing and exporting your own input does not add any of the audition recordings.

## Neural processing and captures

* [RiffSmith](https://github.com/hartmamt/riffsmith#credits-and-licenses) by Matt Hartman, 2026, MIT. The original [Clean](https://github.com/hartmamt/riffsmith/blob/main/public/nam/models/riffsmith-clean.nam) and [Distorted](https://github.com/hartmamt/riffsmith/blob/main/public/nam/models/riffsmith-distorted.nam) files are bundled unchanged. Both are 48 kHz SlimmableContainer captures marked amp_cab. See `RiffSmith-LICENSE.txt`.
* [nam-rs 0.5.1](https://docs.rs/nam-rs/0.5.1/nam_rs/) by Leigh, 2026, MIT. See `nam-rs-LICENSE.txt` and `nam-rs-NOTICE.txt` for the Neural Amp Modeler and other upstream credits. Forge implements the host integration, gain staging, rate conversion and cabinet routing. The [.nam file specification](https://github.com/sdatkinson/neural-amp-modeler/blob/main/docs/source/model-file.rst) describes the model data.

The source tree stores the three licence and notice files in `library/`. The VST3 bundle places them in `Contents/Resources` beside this document.
