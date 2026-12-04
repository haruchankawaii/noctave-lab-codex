# Noctave Piano

Noctave Piano is a Windows x64 VST3 with 32 factory presets and stereo recordings of a Yamaha C5 acoustic grand. Concert Grand uses the original stereo samples with minimal ambience. Piano Angel adds a soft octave layer and longer room decay. The intimate, mix and atmosphere presets are voicings of the same instrument.

The bank covers all 88 keys with 30 recorded positions and 16 recorded dynamic layers. Nearby notes are transposed by at most one semitone. Sample levels are calibrated across velocities to preserve a progressive response when you play harder. Repeated strikes damp the previous voice on that key. The instrument has 88 main voices, string resonance and half-pedal damping. **Sustain Hold** keeps a released note ringing for up to 4000 ms. **Damper Release** then fades the note for up to 2000 ms. **Sustain Pedal** sets a saved minimum damper pedal level. Live or recorded MIDI CC64 can add to that level for the duration of the pedal press. Key and pedal noises are optional and default to zero. Modulation (CC1) raises brightness and ambience. Pitch bend starts at ±2 semitones and follows the Bend Range setting.

## Open in Noctave Lab

Open **Library → Instruments**, drag **Noctave Piano** onto a MIDI track and choose **Open Plug-in Window**. Click a preset in the left panel to load it. Click its star to save it, then choose **Favorites only** to find it. Click a numeric field and press Enter to apply its value. Projects preserve presets and manual settings.

For another Windows x64 host, copy the entire **Noctave Piano.vst3** folder to a directory the host scans. The **Concert Grand.pcm** resource must stay with the bundle. Instances share preloaded attacks. A background thread streams the rest of each active sample into fixed-size buffers during live playback.

## Build

Run `./scripts/build-piano.ps1` from the repository root. The first build uses Python 3.11 or later and FFmpeg to prepare the bank from the pinned, checksum-verified source archive. The script caches the prepared bank under `target/piano-bank`. The resulting `dist/Plugins/Noctave Piano.vst3` bundle requires no Python, FFmpeg or connection at playback time.

## Sample credits

**Salamander Grand Piano V3** by **Alexander Holm**, under Creative Commons Attribution 3.0 Unported. The upstream package was remapped and distributed as lossless FLAC by **kinwie** and SFZ Instruments. Noctave Piano decodes the 48 kHz stereo recordings to signed 24-bit PCM, trims leading silence from note attacks and repacks them into its own bank. Its sampler, release envelopes, room effect, halo layer and presets are Noctave Lab implementations. [Upstream sample repository](https://github.com/sfzinstruments/SalamanderGrandPiano/tree/3382bf9496bba2486f5ab0de55a264d1dfc38404) · [Original recordings](https://archive.org/details/SalamanderGrandPianoV3) · [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/)
