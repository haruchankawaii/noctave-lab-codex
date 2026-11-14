# Noctave Drums

Version 0.13.0 revises the built-in synthesized drum kit introduced in 0.12.0.
It works directly in Noctave
without installing a VST3 or a sample library. This release is a native
instrument; a separate VST3 package is not included.

## Play a kit

1. Open **Browser → Instruments → ＋ Noctave Drums**. The selected MIDI track
   receives the kit; otherwise a new MIDI track is created. An empty MIDI
   track also has **Instrument → Load Noctave Drums**. Replacing an instrument
   preserves clips and effects and is one Undo transaction.
2. Choose a genre preset. Click a kit piece to hear and select it; **Shift**
   gives an accented hit. The strike-strength control changes audition velocity.
   MIDI import, the piano roll and external MIDI controllers also play the kit.
   The **ride is one cymbal**: its raised center plays bell (53), and the bow
   plays ride (51). The snare center plays snare (38), its outer rim plays
   sidestick (37). The hat bow plays closed hat (42), the labeled open edge
   plays open hat (46), and its pedal plays pedal hat (44).
3. Adjust each piece's tuning, body, attack, brightness, decay, level and pan.
   Room amount/size, stereo width, timbre variation and output affect the whole
   kit. Scroll to reach remaining controls. The diagrams illustrate saved
   settings, rather than measuring the current audio signal.
4. **Save preset / Import preset** exchange bounded, validated JSON settings.
   All custom settings persist with the project. Preset names never override
   saved edits. Changes invalidate the native source cache.
5. In **Rhythm**, choose this track as the drum instrument, generate an
   alternative and use **Preview drums** or **Apply new drum MIDI**. Loading
   Noctave Drums selects it as the Rhythm target automatically. Original cue
   recordings and analysis remain unchanged.
6. **Freeze instrument** renders before track effects. WAV export includes
   drum and room tails through the same engine. **All notes off** clears voices
   and room state; ordinary MIDI note-off allows a struck drum to decay.

## Original genre kits

Natural Studio, Modern Metal, Djent, Shoegaze, Post Rock, J-rock, Jazz, Funk,
Indie and Vintage Rock provide different tuning, damping, attack, balance and
room settings. Genre labels describe starting points for editing.

The twelve pieces are Kick, Snare, Rim, Low/Mid/High Tom, Closed/Pedal/Open Hat,
Crash, Ride and Ride Bell. General MIDI note keys are supported; Noctave's
renderer accepts incoming note events on any MIDI channel. Exported drum MIDI
uses the existing drum-channel metadata. The native kit does not provide every
instrument in a complete GM percussion map.

## Sound approach and limits

The revised engine combines resonances informed by coupled head/air measurements, short wooden shell
and stick excitation, membrane-responsive snare wires, dense cymbal resonances
and a stereo room. Kick has a short low-mid thump and beater transient in
addition to its low body. Toms retain a strongly pitched body with paired
upper resonances. Cymbals use up to 256 damped partials and three diffuse bands
whose unequal decays change the sound through the tail. Hard crash hits
develop their wash after the initial impact. Ride bow and bell share one
frequency family with different excitation weights. Velocity changes
excitation and timbre as well as level. Deterministic small hit variations avoid
identical successive strikes while preserving MIDI timing. Closing or pedaling
the hi-hat smoothly chokes ringing open hats.
Set Humanize to zero for identical isolated strikes. Tuning, decay and timbre
edits affect the next strike; level/pan/output changes glide on ringing voices.
Room-size edits glide the delay taps while preserving the existing room tail.
The modal voices and shaped wash approximate these behaviors; they do not
solve membrane/air coupling or a nonlinear plate simulation. Ride and bell
use independent strike voices, sharing geometry rather than ringing state.

Canonical MIDI keys: Kick 36, Snare 38, Rim 37, Low/Mid/High Tom 41/47/50,
Closed/Pedal/Open Hat 42/44/46, Crash 49, Ride 51 and Ride Bell 53. Compatible
GM aliases include 35/40, paired toms, second crash/ride, splash and china
mapped to the corresponding available model. Unsupported keys remain silent.

There are no recorded acoustic samples in the kit. Revision 0.13.0 uses
measurements of 36 CC0 acoustic reference hits to guide spectral and temporal
behavior; the reference recordings are analysis-only. It aims for acoustic
character, with kick, snare and tom body distinguished from metallic cymbals.
It is a compact approximation, not a measured replica of a particular kit or
a claim of equivalence to a large acoustic sample library. Cymbal realism,
brushes, positional sensing, bleed/microphone routing and multi-output stems
remain areas for further development.

The processor uses fixed voice slots and allocates no memory or locks while
rendering. It adds no algorithmic buffering latency; the audio hardware and
host queues still contribute to live delay. Offline tests do not establish
round-trip latency or subjective acoustic realism.

Research, reference provenance and reproducible measurements are documented
in [Acoustic drum revision research](DRUM_RESEARCH_v2.md). Research source code
and sample-library playback are not part of the synthesizer.

For reproducible listening fixtures and an offline DSP probe:

```powershell
. ./scripts/asio-build-env.ps1
cargo run --release --example native_drums_fixture -- .validation/native-drums
```

The example writes ten preset grooves, a separate soft/medium/hard piece demo,
36 independent dry strikes under `isolated`, editable project files and a
synthetic overlapping-cymbal CPU measurement.

The Windows package includes the preset and piece WAVs with editable projects
under **dist/demos**, plus `native-drums-ab.wav`. The A/B file plays each
piece's hard hit for three seconds with the original 0.12.0 sound, then three
seconds with the revised sound, in the twelve-piece order above. Each pair
has equal RMS over its first 1.5 seconds with shared attenuation for headroom;
it is a dry sound comparison rather than loudness normalization of a song.
Kick is the first pair. The comparison truncates each tail at three seconds;
the other demos preserve full final tails.

In `native-drums.wav`, the kits appear in the preset order above, every ten seconds,
with the last room/cymbal tail continuing afterward. The common groove allows
comparing kit sound; genre presets shape the sound rather than generating beats.
`native-drum-pieces.wav` plays the twelve pieces in the order above, with
velocity 0.25, 0.55 and 0.90 two seconds apart. Open the corresponding
`.noctave.json` file to inspect or edit the MIDI in Noctave.
