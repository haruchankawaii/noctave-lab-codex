# Noctave Bass

Noctave Bass is a Windows x64 VST3 with recorded five-string electric basses, 30 factory presets, a parallel bass amp, and MIDI percussion-style articulations. The sample bank is shared across instances and reads from the local bundle. Voices use recorded dynamics and cycle through different takes during repeated notes.

## Play

In Noctave Lab, drag **Noctave Bass** from **Library → Instruments** onto a MIDI track and select **Open Plug-in Window**. Click a preset to load it. Click its star to save it as a favorite. All numeric fields accept typed values. Select **Direct DI** in the amp menu to route the bass to another amp in your FX rack.

**Fingerstyle** and **Pick** use two different recorded basses. **Slap** and **Pop** combine recorded transients with matched electric bass sustains. **Slap & Pop** switches to a pop on hard upper notes. **Muted** uses recorded finger staccato, and **Ghost** uses short dead-string attacks. Send MIDI notes 5–10 to switch among Fingerstyle, Pick, Slap, Pop, Muted, and Ghost during a phrase. The on-screen articulation sets the default.

The lowest note is B0 in **B Standard**, A0 in **Drop A**, G0 in **Drop G**, F♯0 in **Drop F#**, and E0 in **Drop E**. Below the original B0, the instrument retunes the recorded low string. Overlap two nearby notes on a single string with **Legato → Slide** to glide between them. Pitch bend range is configurable. CC1 adds vibrato, and MIDI CC64 acts as the sustain pedal.

## Shape the sound

- **Attack**, **Decay**, and **Sustain Level** shape the note while a key is held.
- **Sustain Hold** lets sustained articulations ring for up to 6000 ms after note-off. **Release** then controls the fade, up to 4000 ms. The pedal can also hold the note until it is released.
- **Low Body** changes the level of the clean low-frequency band. **Amp Blend**, **Drive**, and **Tone** shape the parallel upper band. The signal stays mono-compatible.
- **Sub Impact** adds a short descending, note-dependent low-frequency transient. **Sub Detonation** and **Drop E Impact** use it for isolated accents. **Djent Drop A**, **Thall Drop F#**, and **Thall Drop E** have shorter envelopes and retain a clean fundamental beneath the gritty attack.

## Build and installation

Run `./scripts/build-bass.ps1` from the repository root. The first build uses Python 3.11 or later with NumPy, SciPy and FFmpeg. It downloads selected regions from the published Karoryfer ZIP and pins the other recordings by SHA-256. Assets are cached under `target/bass-bank`. The resulting VST3 plays offline. Keep the entire `Noctave Bass.vst3` bundle together, including its `Contents/Resources` folder, when moving it to another Windows x64 host.

The pick and fingerstyle recordings come from Black And Blue Basses under CC0. The slap and pop material includes CC BY recordings as credited in `THIRD_PARTY_NOTICES.txt`. [Karoryfer Samples](https://shop.karoryfer.com/pages/free-black-and-blue-basses)
